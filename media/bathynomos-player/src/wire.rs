//! What passes between an application and the program that plays for it: a message for each
//! order and for each report, with the files that it is about.

use std::fs::File;
use std::io::{self, IoSlice, IoSliceMut};
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, BorrowedFd, OwnedFd};

use rustix::net::{
    AddressFamily, RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer,
    SendAncillaryMessage, SendFlags, Shutdown, SocketFlags, SocketType, recvmsg, sendmsg, shutdown,
    socketpair,
};
use rustix::{cmsg_space, io as calls};
use serde::{Deserialize, Serialize};

/// Of a message, in bytes. The chapters of a file are cut to fit.
const LONGEST: usize = 128 << 10;
/// That come with a message.
pub const MOST_FILES: usize = 32;

/// One end, and how it sends.
pub struct Wire(OwnedFd, SendFlags);

impl Wire {
    /// Both ends: that of the application, and that of the program. The first never waits to
    /// send: it fails when the program has left too much unread.
    pub fn pair() -> io::Result<(Self, Self)> {
        let (one, other) = socketpair(
            AddressFamily::UNIX,
            SocketType::SEQPACKET,
            SocketFlags::CLOEXEC,
            None,
        )?;
        let application = Self(one, SendFlags::NOSIGNAL | SendFlags::DONTWAIT);
        Ok((application, other.into()))
    }

    /// Nothing more passes: who waits for a message at either end gets none.
    pub fn close(&self) -> io::Result<()> {
        Ok(shutdown(&self.0, Shutdown::Both)?)
    }

    /// At most [`MOST_FILES`] go with it.
    pub fn send(&self, message: &impl Serialize, files: &[impl AsFd]) -> io::Result<()> {
        let message = serde_json::to_vec(message)?;
        let files: Vec<BorrowedFd<'_>> = files.iter().map(AsFd::as_fd).collect();
        let mut space = [MaybeUninit::uninit(); cmsg_space!(ScmRights(MOST_FILES))];
        let mut with = SendAncillaryBuffer::new(&mut space);
        if !files.is_empty() && !with.push(SendAncillaryMessage::ScmRights(&files)) {
            return Err(io::Error::other("too many files for a message"));
        }
        let message = [IoSlice::new(&message)];
        calls::retry_on_intr(|| sendmsg(&self.0, &message, &mut with, self.1))?;
        Ok(())
    }

    /// `None` once the other end is gone.
    pub fn receive<M: for<'a> Deserialize<'a>>(&self) -> io::Result<Option<(M, Vec<File>)>> {
        let mut message = vec![0; LONGEST];
        let mut space = [MaybeUninit::uninit(); cmsg_space!(ScmRights(MOST_FILES))];
        let mut with = RecvAncillaryBuffer::new(&mut space);
        let received = calls::retry_on_intr(|| {
            let into = &mut [IoSliceMut::new(&mut message)];
            recvmsg(&self.0, into, &mut with, RecvFlags::CMSG_CLOEXEC)
        })?;
        if received.bytes == 0 {
            return Ok(None);
        }
        let mut files = Vec::new();
        for message in with.drain() {
            if let RecvAncillaryMessage::ScmRights(given) = message {
                files.extend(given.map(File::from));
            }
        }
        Ok(Some((
            serde_json::from_slice(&message[..received.bytes])?,
            files,
        )))
    }
}

impl From<OwnedFd> for Wire {
    fn from(end: OwnedFd) -> Self {
        Self(end, SendFlags::NOSIGNAL)
    }
}

impl From<Wire> for OwnedFd {
    fn from(wire: Wire) -> Self {
        wire.0
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read as _;

    use super::*;

    #[test]
    fn a_program_that_reads_nothing_holds_nobody() -> io::Result<()> {
        let (application, _program) = Wire::pair()?;
        let sent = (0..100_000).try_for_each(|it| application.send(&it, &[] as &[File]));
        let error = sent.err().map(|error| error.kind());
        assert_eq!(error, Some(io::ErrorKind::WouldBlock));
        Ok(())
    }

    #[test]
    fn a_message_arrives_with_its_files() -> io::Result<()> {
        let (application, program) = Wire::pair()?;
        let files = [File::open("src/wire.rs")?, File::open("src/queue.rs")?];
        application.send(&"both", &files)?;
        application.send(&7, &[] as &[File])?;
        let Some((told, mut files)) = program.receive::<String>()? else {
            panic!("nothing came");
        };
        assert_eq!((&told[..], files.len()), ("both", 2));
        let mut content = String::new();
        files[0].read_to_string(&mut content)?;
        assert_eq!(content, include_str!("wire.rs"));
        assert!(matches!(program.receive()?, Some((7, files)) if files.is_empty()));
        program.send(&2.25, &[] as &[File])?;
        drop(program);
        assert!(matches!(application.receive()?, Some((2.25, _))));
        assert!(application.receive::<f64>()?.is_none());
        Ok(())
    }
}
