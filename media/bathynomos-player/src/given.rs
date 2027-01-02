//! What the program is given to read. It is an open file, or the end of a socket for what the
//! application has to fetch: it then tells the size first, and answers each [`Ask`] with one
//! message, or leaves when it cannot.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::os::fd::OwnedFd;
use std::os::unix::fs::FileTypeExt as _;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::thread;

use rustix::io as calls;
use rustix::net::{
    AddressFamily, RecvFlags, SendFlags, Shutdown, SocketFlags, SocketType, recv, send, shutdown,
    socketpair,
};
use tracing::warn;

/// The most that an answer holds, in bytes.
const PIECE: usize = 64 << 10;

/// Which bytes the program wants: from where in the file, and how many.
type Ask = [u64; 2];

/// What to give the program for `content`, which is then read on a thread of its own. That
/// one ends with the program, or with what it reads.
pub fn give(content: impl Read + Seek + Send + 'static) -> io::Result<File> {
    let (ours, theirs) = socketpair(
        AddressFamily::UNIX,
        SocketType::SEQPACKET,
        SocketFlags::CLOEXEC,
        None,
    )?;
    thread::Builder::new().name("given".into()).spawn(move || {
        if let Err(error) = answer(&ours, content) {
            warn!(%error, "what plays is not read any more");
        }
    })?;
    Ok(theirs.into())
}

fn answer(socket: &OwnedFd, mut content: impl Read + Seek) -> io::Result<()> {
    let size = content.seek(SeekFrom::End(0))?;
    if !tell(socket, &size.to_le_bytes())? {
        return Ok(());
    }
    let mut piece = vec![0; PIECE];
    let mut ask = [[0; 8]; 2];
    while hear(socket, ask.as_flattened_mut())? == size_of::<Ask>() {
        let [place, count]: Ask = ask.map(u64::from_le_bytes);
        content.seek(SeekFrom::Start(place))?;
        let most = usize::try_from(count).unwrap_or(PIECE).min(PIECE);
        let count = content.read(&mut piece[..most])?;
        if count == 0 || !tell(socket, &piece[..count])? {
            break;
        }
    }
    Ok(())
}

/// Whether someone was there to hear it.
fn tell(socket: &OwnedFd, message: &[u8]) -> io::Result<bool> {
    match calls::retry_on_intr(|| send(socket, message, SendFlags::NOSIGNAL)) {
        Ok(_) => Ok(true),
        Err(calls::Errno::PIPE | calls::Errno::CONNRESET) => Ok(false),
        Err(error) => Err(error.into()),
    }
}

/// The length of the message: nothing once the other end is gone.
fn hear(socket: &OwnedFd, into: &mut [u8]) -> io::Result<usize> {
    match calls::retry_on_intr(|| recv(socket, &mut *into, RecvFlags::empty())) {
        Ok((_, count)) => Ok(count),
        Err(calls::Errno::CONNRESET) => Ok(0),
        Err(error) => Err(error.into()),
    }
}

/// The same for the program, which may read it from one thread and [give it
/// up](Self::give_up) from another.
pub struct Given(Kind);

enum Kind {
    File(File),
    Fetched(Fetched),
}

struct Fetched {
    socket: OwnedFd,
    size: OnceLock<u64>,
    place: AtomicU64,
}

impl Given {
    pub fn new(file: File) -> io::Result<Self> {
        let is_fetched = file.metadata()?.file_type().is_socket();
        Ok(Self(if is_fetched {
            Kind::Fetched(Fetched {
                socket: file.into(),
                size: OnceLock::new(),
                place: AtomicU64::new(0),
            })
        } else {
            Kind::File(file)
        }))
    }

    /// Whether what is read ahead is worth keeping, as it may come late.
    pub fn is_fetched(&self) -> bool {
        matches!(self.0, Kind::Fetched(_))
    }

    /// In bytes. It waits for the application.
    pub fn size(&self) -> io::Result<u64> {
        match &self.0 {
            Kind::File(file) => Ok(file.metadata()?.len()),
            Kind::Fetched(fetched) => fetched.size(),
        }
    }

    /// Goes to this place for the next [`Self::read`].
    pub fn go_to(&self, place: u64) -> io::Result<()> {
        match &self.0 {
            Kind::File(file) => {
                let mut file = file;
                file.seek(SeekFrom::Start(place))?;
            }
            Kind::Fetched(fetched) => fetched.place.store(place, Ordering::Relaxed),
        }
        Ok(())
    }

    pub fn read(&self, into: &mut [u8]) -> io::Result<usize> {
        match &self.0 {
            Kind::File(file) => {
                let mut file = file;
                file.read(into)
            }
            Kind::Fetched(fetched) => fetched.read(into),
        }
    }

    /// Who waits for what is fetched does not any more.
    pub fn give_up(&self) {
        if let Kind::Fetched(fetched) = &self.0 {
            // The application may have left already.
            let _ = shutdown(&fetched.socket, Shutdown::Both);
        }
    }
}

impl Fetched {
    fn size(&self) -> io::Result<u64> {
        if let Some(size) = self.size.get() {
            return Ok(*size);
        }
        let mut told = [0; 8];
        if hear(&self.socket, &mut told)? != told.len() {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        Ok(*self.size.get_or_init(|| u64::from_le_bytes(told)))
    }

    fn read(&self, into: &mut [u8]) -> io::Result<usize> {
        let place = self.place.load(Ordering::Relaxed);
        if into.is_empty() || place >= self.size()? {
            return Ok(0);
        }
        let most = into.len().min(PIECE);
        let ask: Ask = [place, most as u64];
        let is_heard = tell(&self.socket, ask.map(u64::to_le_bytes).as_flattened())?;
        let count = if is_heard {
            hear(&self.socket, &mut into[..most])?
        } else {
            0
        };
        if count == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.place.fetch_add(count as u64, Ordering::Relaxed);
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_is_fetched_is_read_as_a_file_is() -> io::Result<()> {
        let content: Vec<u8> = (0..200_000_u32).map(|it| (it % 251) as u8).collect();
        let given = Given::new(give(io::Cursor::new(content.clone()))?)?;
        assert!(given.is_fetched());
        assert_eq!(given.size()?, content.len() as u64);
        let (mut read, mut into) = (Vec::<u8>::new(), vec![0; 100_000]);
        loop {
            match given.read(&mut into)? {
                0 => break,
                count => read.extend(&into[..count]),
            }
        }
        assert_eq!(read, content);
        given.go_to(150_001)?;
        assert_eq!(given.read(&mut into[..3])?, 3);
        assert_eq!(into[..3], content[150_001..150_004]);
        Ok(())
    }

    #[test]
    fn who_gives_up_waits_no_more() -> io::Result<()> {
        struct Stuck;
        impl Read for Stuck {
            fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
                thread::park();
                Ok(0)
            }
        }
        impl Seek for Stuck {
            fn seek(&mut self, _: SeekFrom) -> io::Result<u64> {
                Ok(10)
            }
        }
        let given = Given::new(give(Stuck)?)?;
        given.size()?;
        thread::scope(|scope| {
            let waiting = scope.spawn(|| given.read(&mut [0; 4]));
            given.give_up();
            assert!(waiting.join().is_ok_and(|read| read.is_err()));
        });
        Ok(())
    }
}
