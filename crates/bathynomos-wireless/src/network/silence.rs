//! Whether a Wi-Fi connection that is up still carries anything.
//!
//! A driver or an access point can fail in a way that leaves the connection up while the kernel
//! drops every frame that comes for the console, such as when it takes a wrong counter for the
//! reference and all that follow for repeats. Only new keys end it.
//!
//! The kernel tells both halves of it, to anyone and without a question to the network. It
//! already checks each neighbour that the console talks to and that stops answering, and it
//! counts the frames it drops. Neither is enough alone: a router that is off does not answer,
//! and on any network some frames are dropped, those the console itself sent to all among them.
//! So a neighbour that stops answering is asked for a known number of answers. If they are
//! dropped, they came, and the connection lost them; if nothing more is dropped than just
//! before or just after, nobody answers, and the connection is not at fault.
//!
//! Nothing wakes up while the neighbours answer. A driver that does not tell what it drops is
//! never at fault here.

use std::collections::hash_map::Entry;
use std::collections::{HashMap, HashSet};
use std::io;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, SocketAddrV6};
use std::os::fd::OwnedFd;
use std::pin::pin;
use std::time::{Duration, Instant};

use async_io::{Async, Timer};
use futures_util::future::{Either, select};
use rustix::io::Errno;
use rustix::net::netdevice::name_to_index;
use rustix::net::netlink::{self, SocketAddrNetlink};
use rustix::net::{
    AddressFamily, Protocol, RecvFlags, SendFlags, SocketType, bind, ipproto, recv, send, sendto,
    socket,
};
use tracing::info;

/// What is dropped is counted over this long before the questions, while they are asked, and
/// after if the connection looks at fault. A neighbour can be asked nothing once the kernel has
/// given up on it, after three seconds unless a router says otherwise: the first two fit in them.
const COUNTED_OVER: Duration = Duration::from_millis(1200);
/// The questions are asked at the start of it, to leave time for the last answers.
const ASKED_OVER: Duration = Duration::from_millis(1000);
/// How many more frames must be dropped at the least while the questions are asked.
const MARGIN: u64 = 10;
/// Beyond this many, the frames dropped anyway hide the answers.
const MOST_QUESTIONS: u32 = 100;

/// Waits until `interface` loses what its neighbours answer.
pub async fn lost(interface: &str) -> io::Result<()> {
    let mut neighbours = Neighbours::follow(interface)?;
    let mut drops = Drops::of(interface).await?;
    loop {
        // One may have stopped answering during the last count.
        while neighbours.questioned.is_empty() {
            neighbours.next().await?;
        }
        if loses_answers(&mut neighbours, &mut drops).await? {
            return Ok(());
        }
    }
}

/// Whether the interface loses the answers of the neighbours that the kernel questions. Ends
/// early once they have answered.
async fn loses_answers(neighbours: &mut Neighbours, drops: &mut Drops) -> io::Result<bool> {
    let start = drops.count().await?;
    if neighbours.settle(Instant::now() + COUNTED_OVER).await? || neighbours.questioned.is_empty() {
        return Ok(false);
    }
    let before = drops.count().await?;
    let (Some(start), Some(before)) = (start, before) else {
        return Ok(false);
    };
    let unasked = before.saturating_sub(start);
    let margin = margin(unasked);
    let questions = u32::try_from(2 * margin).unwrap_or(u32::MAX);
    if questions > MOST_QUESTIONS {
        info!(unasked, "too many frames dropped to tell why");
        return Ok(false);
    }
    if neighbours.ask(questions).await? {
        return Ok(false);
    }
    let Some(end) = drops.count().await? else {
        return Ok(false);
    };
    let asked = end.saturating_sub(before);
    info!(
        unasked,
        asked, "a neighbour does not answer; frames dropped"
    );
    if asked < unasked + margin {
        return Ok(false);
    }
    // More may be dropped from now on for another reason, such as a game that begins to look
    // for others.
    if neighbours.settle(Instant::now() + COUNTED_OVER).await? {
        return Ok(false);
    }
    let Some(after) = drops.count().await? else {
        return Ok(false);
    };
    let unasked = after.saturating_sub(end);
    info!(unasked, "frames dropped after");
    Ok(asked >= unasked + margin)
}

/// How many more frames must be dropped than the `unasked` ones: what a console sends to all
/// comes back in bursts, so their number varies with it.
fn margin(unasked: u64) -> u64 {
    MARGIN + unasked / 2
}

/// Waits until a neighbour of `interface` answers again.
pub async fn over(interface: &str) -> io::Result<()> {
    let mut neighbours = Neighbours::follow(interface)?;
    while neighbours.next().await? != Reachability::Answers {}
    Ok(())
}

/// Echo requests to a neighbour, which need no privilege through this kind of socket.
struct Echo {
    socket: OwnedFd,
    to: SocketAddr,
    /// The type of the message, of ICMP or of ICMPv6.
    kind: u8,
}

impl Echo {
    fn to(neighbour: IpAddr, interface: u32) -> io::Result<Echo> {
        let (family, protocol, to, kind) = match neighbour {
            IpAddr::V4(_) => (
                AddressFamily::INET,
                ipproto::ICMP,
                SocketAddr::new(neighbour, 0),
                8,
            ),
            IpAddr::V6(address) => (
                AddressFamily::INET6,
                ipproto::ICMPV6,
                SocketAddrV6::new(address, 0, 0, interface).into(),
                128,
            ),
        };
        Ok(Echo {
            socket: socket(family, SocketType::DGRAM, Some(protocol))?,
            to,
            kind,
        })
    }

    fn ask(&self, sequence: u32) -> io::Result<()> {
        // Type, code, then the checksum and the identifier, which the kernel fills in.
        let mut message = [0; 8];
        message[0] = self.kind;
        message[6..].copy_from_slice(&(sequence as u16).to_be_bytes());
        match sendto(&self.socket, &message, SendFlags::DONTWAIT, &self.to) {
            // The network can go at any time, and the device can be busy: a question less.
            Ok(_)
            | Err(Errno::AGAIN | Errno::NOBUFS | Errno::NETUNREACH | Errno::HOSTUNREACH)
            | Err(Errno::NETDOWN | Errno::ADDRNOTAVAIL) => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}

/// What the kernel knows of a neighbour that the console talks to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Reachability {
    Answers,
    /// It gave no sign for a while: the kernel asks it for one, three times, a second apart.
    Questioned,
    /// It did not answer, or nothing asks it for now.
    Unknown,
}

/// The kernel's news of the neighbours of an interface.
struct Neighbours {
    netlink: Netlink,
    interface: u32,
    /// Those that the kernel questions now.
    questioned: HashSet<IpAddr>,
}

/// `RTMGRP_NEIGH`.
const NEIGHBOUR_GROUP: u32 = 4;

impl Neighbours {
    fn follow(interface: &str) -> io::Result<Neighbours> {
        // NETLINK_ROUTE is the protocol 0.
        let netlink = Netlink::open(None, NEIGHBOUR_GROUP)?;
        let interface = name_to_index(&netlink.socket, interface)?;
        Ok(Neighbours {
            netlink,
            interface,
            questioned: HashSet::new(),
        })
    }

    async fn next(&mut self) -> io::Result<Reachability> {
        loop {
            match self.netlink.receive().await {
                Ok(message) => {
                    if let Some((neighbour, reachability)) =
                        read_neighbour(&message, self.interface)
                    {
                        if reachability == Reachability::Questioned {
                            self.questioned.insert(neighbour);
                        } else {
                            self.questioned.remove(&neighbour);
                        }
                        return Ok(reachability);
                    }
                }
                // Some news was lost, perhaps that of a neighbour no longer questioned.
                Err(error) if Errno::from_io_error(&error) == Some(Errno::NOBUFS) => {
                    self.questioned.clear();
                }
                Err(error) => return Err(error),
            }
        }
    }

    /// Follows them until `end`, or until one of them answers: the connection carries
    /// something. Gives whether one did.
    async fn settle(&mut self, end: Instant) -> io::Result<bool> {
        let answer = pin!(async {
            while self.next().await? != Reachability::Answers {}
            Ok(())
        });
        match select(answer, Timer::at(end)).await {
            Either::Left((answer, _)) => answer.map(|()| true),
            Either::Right(_) => Ok(false),
        }
    }

    /// Asks each of those questioned for as many answers, over [`COUNTED_OVER`]. Gives whether
    /// one of them is known to answer by the end.
    async fn ask(&mut self, questions: u32) -> io::Result<bool> {
        let start = Instant::now();
        let mut echoes = HashMap::new();
        for question in 0..questions {
            for neighbour in &self.questioned {
                let echo = match echoes.entry(*neighbour) {
                    Entry::Occupied(echo) => echo.into_mut(),
                    Entry::Vacant(place) => place.insert(Echo::to(*neighbour, self.interface)?),
                };
                echo.ask(question)?;
            }
            let next = start + ASKED_OVER * (question + 1) / questions;
            if self.settle(next).await? {
                return Ok(true);
            }
        }
        self.settle(start + COUNTED_OVER).await
    }
}

const RTM_NEWNEIGH: u16 = 28;
const RTM_DELNEIGH: u16 = 29;
/// `NDA_DST`.
const NEIGHBOUR_ADDRESS: u16 = 1;
const NUD_REACHABLE: u16 = 0x02;
const NUD_PROBE: u16 = 0x10;

/// Reads a `struct ndmsg` and its attributes, if it is about `interface`.
fn read_neighbour(message: &Received, interface: u32) -> Option<(IpAddr, Reachability)> {
    let (header, attributes) = message.body.split_first_chunk::<12>()?;
    let [_, _, _, _, a, b, c, d, low, high, _, _] = *header;
    if u32::from_ne_bytes([a, b, c, d]) != interface {
        return None;
    }
    let address = attribute(attributes, NEIGHBOUR_ADDRESS)?;
    let address = if let Ok(address) = <[u8; 4]>::try_from(address) {
        Ipv4Addr::from(address).into()
    } else {
        Ipv6Addr::from(<[u8; 16]>::try_from(address).ok()?).into()
    };
    let reachability = match (message.kind, u16::from_ne_bytes([low, high])) {
        (RTM_NEWNEIGH, NUD_REACHABLE) => Reachability::Answers,
        (RTM_NEWNEIGH, NUD_PROBE) => Reachability::Questioned,
        (RTM_NEWNEIGH | RTM_DELNEIGH, _) => Reachability::Unknown,
        _ => return None,
    };
    Some((address, reachability))
}

/// How many frames the kernel received and dropped on a Wi-Fi interface.
struct Drops {
    netlink: Netlink,
    /// The number of `nl80211`, which each start of the kernel chooses.
    nl80211: u16,
    interface: u32,
}

/// `GENL_ID_CTRL`, and what asks it for the number of a family by its name.
const CONTROLLER: u16 = 16;
const GET_FAMILY: u8 = 3;
const FAMILY_ID: u16 = 1;
const FAMILY_NAME: u16 = 2;
const NL80211_CMD_GET_STATION: u8 = 17;
const NL80211_ATTR_IFINDEX: u16 = 3;
const NL80211_ATTR_STA_INFO: u16 = 21;
const NL80211_STA_INFO_RX_DROP_MISC: u16 = 28;

impl Drops {
    async fn of(interface: &str) -> io::Result<Drops> {
        let mut netlink = Netlink::open(Some(netlink::GENERIC), 0)?;
        let interface = name_to_index(&netlink.socket, interface)?;
        let nl80211 = netlink
            .ask(CONTROLLER, GET_FAMILY, false, (FAMILY_NAME, b"nl80211\0"))
            .await?
            .iter()
            .find_map(|family| attribute(family, FAMILY_ID)?.try_into().ok())
            .map(u16::from_ne_bytes)
            .ok_or(io::ErrorKind::NotFound)?;
        Ok(Drops {
            netlink,
            nl80211,
            interface,
        })
    }

    /// Counts from the start of the link; `None` while there is none, as when the console moves
    /// from an access point to another.
    async fn count(&mut self) -> io::Result<Option<u64>> {
        let interface = (NL80211_ATTR_IFINDEX, &self.interface.to_ne_bytes()[..]);
        let stations = self
            .netlink
            .ask(self.nl80211, NL80211_CMD_GET_STATION, true, interface)
            .await?;
        stations
            .iter()
            .map(|station| {
                let known = attribute(station, NL80211_ATTR_STA_INFO)?;
                let dropped = attribute(known, NL80211_STA_INFO_RX_DROP_MISC)?;
                Some(u64::from_ne_bytes(dropped.try_into().ok()?))
            })
            .reduce(|sum, dropped| Some(sum?.wrapping_add(dropped?)))
            .map(|dropped| dropped.ok_or_else(|| io::ErrorKind::Unsupported.into()))
            .transpose()
    }
}

const NLM_F_REQUEST: u16 = 0x1;
const NLM_F_DUMP: u16 = 0x300;
const NLMSG_ERROR: u16 = 2;
const NLMSG_DONE: u16 = 3;
const HEADER: usize = 16;
const GENERIC_HEADER: usize = 4;

/// A netlink message, without its header.
struct Received {
    kind: u16,
    sequence: u32,
    body: Vec<u8>,
}

/// A netlink socket, to the kernel alone.
struct Netlink {
    socket: Async<OwnedFd>,
    /// What was received and is not read yet.
    received: Vec<u8>,
    sequence: u32,
}

impl Netlink {
    fn open(protocol: Option<Protocol>, groups: u32) -> io::Result<Netlink> {
        let socket = socket(AddressFamily::NETLINK, SocketType::RAW, protocol)?;
        bind(&socket, &SocketAddrNetlink::new(0, groups))?;
        Ok(Netlink {
            socket: Async::new(socket)?,
            received: Vec::new(),
            sequence: 0,
        })
    }

    async fn receive(&mut self) -> io::Result<Received> {
        loop {
            if let Some((message, rest)) = split_message(&self.received) {
                self.received.drain(..rest);
                return Ok(message);
            }
            let mut buffer = vec![0; 32 * 1024];
            let (length, _) = self
                .socket
                .read_with(|socket| Ok(recv(socket, &mut buffer[..], RecvFlags::empty())?))
                .await?;
            buffer.truncate(length);
            self.received = buffer;
        }
    }

    /// Asks a family of generic netlink; gives the attributes of each answer, of which there
    /// can be several in a `dump` only.
    async fn ask(
        &mut self,
        family: u16,
        command: u8,
        dump: bool,
        (kind, value): (u16, &[u8]),
    ) -> io::Result<Vec<Vec<u8>>> {
        self.sequence = self.sequence.wrapping_add(1);
        let flags = NLM_F_REQUEST | if dump { NLM_F_DUMP } else { 0 };
        let attribute = 4 + value.len();
        let length = HEADER + GENERIC_HEADER + attribute.next_multiple_of(4);
        let mut request = Vec::with_capacity(length);
        request.extend((length as u32).to_ne_bytes());
        request.extend(family.to_ne_bytes());
        request.extend(flags.to_ne_bytes());
        request.extend(self.sequence.to_ne_bytes());
        request.extend([0; 4]);
        request.extend([command, 0, 0, 0]);
        request.extend((attribute as u16).to_ne_bytes());
        request.extend(kind.to_ne_bytes());
        request.extend(value);
        request.resize(length, 0);
        send(&self.socket, &request, SendFlags::empty())?;

        let mut answers = Vec::new();
        loop {
            let message = self.receive().await?;
            if message.sequence != self.sequence {
                continue;
            }
            match message.kind {
                NLMSG_DONE => return Ok(answers),
                NLMSG_ERROR => {
                    let code = message
                        .body
                        .first_chunk()
                        .map_or(0, |it| i32::from_ne_bytes(*it));
                    return Err(io::Error::from_raw_os_error(-code));
                }
                _ => answers.extend(message.body.get(GENERIC_HEADER..).map(<[u8]>::to_vec)),
            }
            if !dump {
                return Ok(answers);
            }
        }
    }
}

/// The first message of `received`, and where the next one starts.
fn split_message(received: &[u8]) -> Option<(Received, usize)> {
    let (header, _) = received.split_first_chunk::<HEADER>()?;
    let [a, b, c, d, low, high, _, _, e, f, g, h, ..] = *header;
    let length = u32::from_ne_bytes([a, b, c, d]) as usize;
    let message = Received {
        kind: u16::from_ne_bytes([low, high]),
        sequence: u32::from_ne_bytes([e, f, g, h]),
        body: received.get(HEADER..length)?.to_vec(),
    };
    let next = length.next_multiple_of(4).min(received.len());
    Some((message, next))
}

/// The value of the first netlink attribute of a kind.
fn attribute(mut attributes: &[u8], kind: u16) -> Option<&[u8]> {
    /// The two highest bits of the kind are flags.
    const KIND: u16 = 0x3fff;
    loop {
        let (&[a, b, c, d], _) = attributes.split_first_chunk()?;
        let length = usize::from(u16::from_ne_bytes([a, b]));
        let value = attributes.get(4..length)?;
        if u16::from_ne_bytes([c, d]) & KIND == kind {
            return Some(value);
        }
        attributes = attributes.get(length.next_multiple_of(4)..)?;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A message as the kernel lays it out, with a `body` that may end unaligned.
    fn message(kind: u16, body: &[u8]) -> Vec<u8> {
        let mut message = ((HEADER + body.len()) as u32).to_ne_bytes().to_vec();
        message.extend(kind.to_ne_bytes());
        message.extend([0; 2]);
        message.extend(7_u32.to_ne_bytes());
        message.extend([0; 4]);
        message.extend(body);
        message.resize(message.len().next_multiple_of(4), 0);
        message
    }

    /// A neighbour on the interface 3.
    fn neighbour(address: &[u8], state: u16) -> Vec<u8> {
        let mut body = vec![2, 0, 0, 0, 3, 0, 0, 0];
        body[4..8].copy_from_slice(&3_i32.to_ne_bytes());
        body.extend(state.to_ne_bytes());
        body.extend([0; 2]);
        // Its hardware address, then its address.
        for (kind, value) in [(2_u16, &[1; 6][..]), (NEIGHBOUR_ADDRESS, address)] {
            body.extend(((4 + value.len()) as u16).to_ne_bytes());
            body.extend(kind.to_ne_bytes());
            body.extend(value);
            body.resize(body.len().next_multiple_of(4), 0);
        }
        message(RTM_NEWNEIGH, &body)
    }

    #[test]
    fn neighbours_are_read_one_after_the_other() -> Result<(), &'static str> {
        let router = [192, 0, 2, 1];
        let other = Ipv6Addr::LOCALHOST;
        let mut received = neighbour(&router, NUD_PROBE);
        received.extend(neighbour(&other.octets(), NUD_REACHABLE));
        let (first, next) = split_message(&received).ok_or("no message")?;
        assert_eq!(first.sequence, 7);
        assert_eq!(
            read_neighbour(&first, 3),
            Some((IpAddr::from(router), Reachability::Questioned))
        );
        assert_eq!(read_neighbour(&first, 4), None);
        let (second, end) = split_message(&received[next..]).ok_or("no second message")?;
        assert_eq!(
            read_neighbour(&second, 3),
            Some((other.into(), Reachability::Answers))
        );
        assert_eq!(next + end, received.len());
        assert!(split_message(&[]).is_none());
        Ok(())
    }

    #[test]
    fn a_message_cut_short_is_no_message() {
        let whole = neighbour(&[192, 0, 2, 1], NUD_PROBE);
        for length in 0..whole.len() {
            assert!(split_message(&whole[..length]).is_none(), "{length}");
        }
        for length in 0..whole.len() - HEADER {
            let cut = Received {
                kind: RTM_NEWNEIGH,
                sequence: 0,
                body: whole[HEADER..][..length].to_vec(),
            };
            assert_eq!(read_neighbour(&cut, 3), None, "{length}");
        }
        // An attribute that is too short to be one.
        assert_eq!(attribute(&[0, 0, 5, 0], 1), None);
    }
}
