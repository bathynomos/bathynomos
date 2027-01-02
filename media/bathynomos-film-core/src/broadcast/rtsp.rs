//! A channel over RTSP (RFC 2326), whose pictures come as MPEG-TS in RTP packets (RFC 3550
//! and 2250). The boxes that send this only do so over UDP.

use std::collections::BTreeMap;
use std::io::{self, BufRead, BufReader, Read, Write};
use std::net::{IpAddr, TcpStream, ToSocketAddrs as _, UdpSocket};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use tracing::debug;

use super::Error;

const PORT: u16 = 554;
/// The box is at home.
const ANSWER_WITHIN: Duration = Duration::from_secs(5);
/// A channel that is silent for longer is gone.
const SILENCE: Duration = Duration::from_secs(5);
/// A visit lasts this long by itself, unless the box says otherwise.
const VISIT: Duration = Duration::from_secs(60);
const SHORTEST_VISIT: Duration = Duration::from_secs(10);
/// The most that an answer holds, in bytes.
const LARGEST_ANSWER: u64 = 64 << 10;
/// The most that a packet holds, in bytes.
const LARGEST_PACKET: usize = 64 << 10;
/// RTP's name for MPEG-TS.
const MPEG_TS: u8 = 33;
/// The packets that wait for one that is late. It is lost once there are more.
const MOST_WAITING: usize = 32;
/// A search for two ports in a row that are free.
const MOST_TRIES: usize = 50;

/// The channel at this address, without its scheme.
pub fn open(address: &str) -> Result<Received, Error> {
    let host = address.split('/').next().unwrap_or_default();
    let mut line = Line::connect(host)?;
    let url = format!("rtsp://{address}");
    let described = line.ask("DESCRIBE", &url, &[("Accept", "application/sdp")])?;
    let track = described.track(&url).ok_or(Error::Unknown)?;
    let (packets, control) = ports(line.stream.get_ref().local_addr()?.ip())?;
    let transport = format!(
        "RTP/AVP;unicast;client_port={}-{}",
        packets.local_addr()?.port(),
        control.local_addr()?.port(),
    );
    let set_up = line.ask("SETUP", &track, &[("Transport", &transport)])?;
    let (visit, lasts) = set_up.visit().ok_or(Error::Unknown)?;
    line.ask(
        "PLAY",
        &url,
        &[("Session", &visit), ("Range", "npt=0.000-")],
    )?;

    let sender = line.stream.get_ref().peer_addr()?.ip();
    packets.set_read_timeout(Some(SILENCE))?;
    let (presence, absence) = mpsc::channel();
    thread::Builder::new()
        .name("channel".into())
        .spawn(move || {
            // The box sends nothing that is needed there, but sends it to an open port.
            let _control = control;
            while absence.recv_timeout(lasts / 2) == Err(RecvTimeoutError::Timeout) {
                if let Err(error) = line.ask("OPTIONS", &url, &[("Session", &visit)]) {
                    debug!(%error, "the box does not hear that a channel is watched");
                    return;
                }
            }
            if let Err(error) = line.ask("TEARDOWN", &url, &[("Session", &visit)]) {
                debug!(%error, "the box does not hear that a channel is left");
            }
        })?;
    let mut received = Received {
        packets,
        sender,
        order: Order::default(),
        piece: Vec::new(),
        read: 0,
        _presence: presence,
    };
    received.receive()?;
    Ok(received)
}

/// Two ports in a row, the first one even, as RTP wants them.
fn ports(here: IpAddr) -> io::Result<(UdpSocket, UdpSocket)> {
    for _ in 0..MOST_TRIES {
        let first = UdpSocket::bind((here, 0))?;
        let port = first.local_addr()?.port();
        if port.is_multiple_of(2)
            && let Ok(second) = UdpSocket::bind((here, port + 1))
        {
            return Ok((first, second));
        }
    }
    Err(io::ErrorKind::AddrInUse.into())
}

/// Where the box is asked things, one after the other.
struct Line {
    stream: BufReader<TcpStream>,
    count: u32,
}

struct Answer {
    headers: Vec<(String, String)>,
    body: String,
}

impl Line {
    fn connect(host: &str) -> io::Result<Self> {
        let has_port = host
            .rsplit_once(':')
            .is_some_and(|(_, port)| port.parse::<u16>().is_ok());
        let host = if has_port {
            host.to_owned()
        } else {
            format!("{host}:{PORT}")
        };
        let mut failure = io::ErrorKind::NotFound.into();
        for address in host.to_socket_addrs()? {
            match TcpStream::connect_timeout(&address, ANSWER_WITHIN) {
                Ok(stream) => {
                    stream.set_read_timeout(Some(ANSWER_WITHIN))?;
                    stream.set_write_timeout(Some(ANSWER_WITHIN))?;
                    return Ok(Self {
                        stream: BufReader::new(stream),
                        count: 0,
                    });
                }
                Err(error) => failure = error,
            }
        }
        Err(failure)
    }

    fn ask(&mut self, what: &str, url: &str, headers: &[(&str, &str)]) -> Result<Answer, Error> {
        self.count += 1;
        let mut asked = format!("{what} {url} RTSP/1.0\r\nCSeq: {}\r\n", self.count);
        for (name, value) in headers {
            asked += &format!("{name}: {value}\r\n");
        }
        asked += "\r\n";
        self.stream.get_mut().write_all(asked.as_bytes())?;
        self.hear()
    }

    fn hear(&mut self) -> Result<Answer, Error> {
        let mut told = self.stream.by_ref().take(LARGEST_ANSWER);
        let mut next = || -> io::Result<String> {
            let mut line = String::new();
            told.read_line(&mut line)?;
            if !line.ends_with('\n') {
                return Err(io::ErrorKind::UnexpectedEof.into());
            }
            line.truncate(line.trim_end().len());
            Ok(line)
        };
        let status = next()?;
        let status = status
            .strip_prefix("RTSP/")
            .and_then(|it| it.split(' ').nth(1)?.parse().ok())
            .ok_or(Error::Unknown)?;
        let mut headers = Vec::new();
        loop {
            let line = next()?;
            if line.is_empty() {
                break;
            }
            if let Some((name, value)) = line.split_once(':') {
                headers.push((name.trim().to_owned(), value.trim().to_owned()));
            }
        }
        let mut answer = Answer {
            headers,
            body: String::new(),
        };
        let length = answer.header("Content-Length").map(str::parse);
        if let Some(length) = length {
            let length = length.map_err(|_| Error::Unknown)?;
            let mut body = Vec::new();
            told.take(length).read_to_end(&mut body)?;
            if body.len() as u64 != length {
                return Err(Error::Unknown);
            }
            answer.body = String::from_utf8_lossy(&body).into_owned();
        }
        if status == 200 {
            Ok(answer)
        } else {
            Err(Error::Refused(status))
        }
    }
}

impl Answer {
    fn header(&self, name: &str) -> Option<&str> {
        let mut headers = self.headers.iter();
        headers
            .find(|(it, _)| it.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }

    /// The address of what is sent as MPEG-TS, when the channel at `url` is described.
    fn track(&self, url: &str) -> Option<String> {
        let mut lines = self.body.lines();
        let is_ts = |line: &str| {
            line.strip_prefix("m=")
                .is_some_and(|it| it.split(' ').skip(3).any(|it| it == MPEG_TS.to_string()))
        };
        lines.by_ref().find(|line| is_ts(line))?;
        let control = lines
            .take_while(|line| !line.starts_with("m="))
            .find_map(|line| line.strip_prefix("a=control:"));
        let base = self.header("Content-Base").unwrap_or(url);
        Some(match control {
            None | Some("*") => base.to_owned(),
            Some(whole) if whole.contains("://") => whole.to_owned(),
            Some(part) => format!("{}/{part}", base.trim_end_matches('/')),
        })
    }

    /// The name of the visit, and how long it lasts when nothing is asked.
    fn visit(&self) -> Option<(String, Duration)> {
        let mut parts = self.header("Session")?.split(';').map(str::trim);
        let name = parts.next()?.to_owned();
        let seconds = parts.find_map(|it| it.strip_prefix("timeout=")?.parse().ok());
        let lasts = seconds.map_or(VISIT, Duration::from_secs);
        Some((name, lasts.max(SHORTEST_VISIT)))
    }
}

/// The channel, until it is dropped.
pub struct Received {
    packets: UdpSocket,
    sender: IpAddr,
    order: Order,
    /// What was received last, and how much of it was read.
    piece: Vec<u8>,
    read: usize,
    /// The box is told that the channel is left once this is gone.
    _presence: Sender<()>,
}

impl Received {
    fn receive(&mut self) -> io::Result<()> {
        let mut packet = [0; LARGEST_PACKET];
        loop {
            if let Some(piece) = self.order.next() {
                (self.piece, self.read) = (piece, 0);
                return Ok(());
            }
            let (count, from) = self.packets.recv_from(&mut packet)?;
            if from.ip() == self.sender
                && let Some((number, content)) = content(&packet[..count])
            {
                self.order.put(number, content.to_vec());
            }
        }
    }
}

impl Read for Received {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        if self.read == self.piece.len() {
            self.receive()?;
        }
        let count = (&self.piece[self.read..]).read(into)?;
        self.read += count;
        Ok(count)
    }
}

/// The number of an RTP packet and what it holds, if it is some of the channel.
fn content(packet: &[u8]) -> Option<(u16, &[u8])> {
    let (head, mut rest) = packet.split_at_checked(12)?;
    if head[0] >> 6 != 2 || head[1] & 0x7f != MPEG_TS {
        return None;
    }
    rest = rest.get(usize::from(head[0] & 0x0f) * 4..)?;
    if head[0] & 0x10 != 0 {
        let words = u16::from_be_bytes([*rest.get(2)?, *rest.get(3)?]);
        rest = rest.get(4 + usize::from(words) * 4..)?;
    }
    if head[0] & 0x20 != 0 {
        let padding = usize::from(*rest.last()?);
        rest = rest.get(..rest.len().checked_sub(padding)?)?;
    }
    let number = u16::from_be_bytes([head[2], head[3]]);
    (!rest.is_empty()).then_some((number, rest))
}

/// Puts the packets back in the order in which they were sent.
#[derive(Default)]
struct Order {
    /// The number of the next packet, counted without going back to zero.
    next: Option<u64>,
    waiting: BTreeMap<u64, Vec<u8>>,
}

impl Order {
    fn put(&mut self, number: u16, content: Vec<u8>) {
        // Far enough from zero for what is late.
        let next = *self.next.get_or_insert(u64::from(number) + (1 << 16));
        let ahead = number.wrapping_sub(next as u16).cast_signed();
        let place = next.saturating_add_signed(ahead.into());
        if place >= next {
            self.waiting.insert(place, content);
        } else if next - place > MOST_WAITING as u64 {
            // The box counts from another number.
            self.waiting.clear();
            self.waiting.insert(place, content);
            self.next = Some(place);
        }
    }

    fn next(&mut self) -> Option<Vec<u8>> {
        let first = self.waiting.first_entry()?;
        if Some(*first.key()) != self.next && self.waiting.len() <= MOST_WAITING {
            return None;
        }
        let (place, content) = self.waiting.pop_first()?;
        self.next = Some(place + 1);
        Some(content)
    }
}

#[cfg(test)]
mod tests {
    use std::net::{SocketAddr, TcpListener};
    use std::thread::JoinHandle;

    use super::*;

    fn packet(number: u16, content: &[u8]) -> Vec<u8> {
        let mut packet = vec![0x80, MPEG_TS];
        packet.extend(number.to_be_bytes());
        packet.extend([0; 8]);
        packet.extend(content);
        packet
    }

    /// Sends these packets to who comes, then tells what it was asked.
    fn a_box(packets: Vec<Vec<u8>>) -> io::Result<(SocketAddr, JoinHandle<io::Result<String>>)> {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = listener.local_addr()?;
        let answers = move || {
            let (mut stream, guest) = listener.accept()?;
            let mut lines = BufReader::new(stream.try_clone()?).lines();
            let (mut asked, mut port) = (String::new(), 0);
            while let Some(first) = lines.next().transpose()? {
                let mut headers = String::new();
                while let Some(line) = lines.next().transpose()?.filter(|it| !it.is_empty()) {
                    headers += &line;
                }
                let what = first.split(' ').next().unwrap_or_default();
                asked += &format!("{first}\n");
                let sdp = "v=0\r\nm=audio 0 RTP/AVP 14\r\na=control:no\r\nm=video 0 RTP/AVP 33\r\na=control:track\r\n";
                let more = match what {
                    "DESCRIBE" => format!("Content-Length: {}\r\n\r\n{sdp}", sdp.len()),
                    "SETUP" => {
                        let pair = headers.split_once("client_port=");
                        let first = pair.and_then(|(_, it)| it.split('-').next()?.parse().ok());
                        port = first.unwrap_or_default();
                        "Session: abc;timeout=30\r\n\r\n".to_owned()
                    }
                    _ => "\r\n".to_owned(),
                };
                write!(stream, "RTSP/1.0 200 OK\r\n{more}")?;
                if what == "PLAY" {
                    let socket = UdpSocket::bind("127.0.0.1:0")?;
                    for packet in &packets {
                        socket.send_to(packet, (guest.ip(), port))?;
                    }
                }
            }
            Ok(asked)
        };
        Ok((address, thread::spawn(answers)))
    }

    #[test]
    fn a_channel_is_received_in_order_until_it_is_left() -> Result<(), Box<dyn std::error::Error>> {
        let packets = vec![
            packet(65535, b"one "),
            packet(1, b"three"),
            packet(0, b"two "),
        ];
        let (address, answers) = a_box(packets)?;
        let mut channel = open(&format!("{address}/stream?service=201"))?;
        let mut content = [0; 13];
        channel.read_exact(&mut content)?;
        assert_eq!(&content, b"one two three");
        drop(channel);
        let asked = answers.join().map_err(|_| "the box failed")??;
        let url = format!("rtsp://{address}/stream?service=201");
        let expected = [
            format!("DESCRIBE {url} RTSP/1.0"),
            format!("SETUP {url}/track RTSP/1.0"),
            format!("PLAY {url} RTSP/1.0"),
            format!("TEARDOWN {url} RTSP/1.0"),
        ];
        assert!(asked.lines().eq(expected), "{asked}");
        Ok(())
    }

    #[test]
    fn what_a_packet_adds_to_the_channel_is_left_out() {
        let mut dressed = vec![0xb1, MPEG_TS | 0x80, 0, 7];
        dressed.extend([0; 8 + 4]);
        dressed.extend([0, 0, 0, 1, 9, 9, 9, 9]);
        dressed.extend(b"ts");
        dressed.extend([0, 0, 3]);
        assert_eq!(content(&dressed), Some((7, b"ts".as_slice())));
        for length in 0..dressed.len() {
            // Nothing is read past the end of one that is cut.
            content(&dressed[..length]);
        }
        assert_eq!(content(&packet(1, b"")), None);
    }

    #[test]
    fn a_packet_that_is_lost_is_not_waited_for_long() {
        let mut order = Order::default();
        order.put(10, vec![10]);
        assert_eq!(order.next(), Some(vec![10]));
        for number in 12..12 + MOST_WAITING as u16 {
            order.put(number, vec![number as u8]);
            assert_eq!(order.next(), None);
        }
        order.put(100, vec![100]);
        assert_eq!(order.next(), Some(vec![12]));
        assert_eq!(order.next(), Some(vec![13]));
    }
}
