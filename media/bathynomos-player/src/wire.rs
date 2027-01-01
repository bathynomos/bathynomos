//! What passes between an application and the program that plays for it: one message for
//! each order, with the file that it is about, and one for each report.

use std::convert::Infallible;
use std::fs::File;
use std::io::{self, IoSlice, IoSliceMut};
use std::mem::MaybeUninit;
use std::os::fd::{AsFd, OwnedFd};

use rustix::net::{
    AddressFamily, RecvAncillaryBuffer, RecvAncillaryMessage, RecvFlags, SendAncillaryBuffer,
    SendAncillaryMessage, SendFlags, Shutdown, SocketFlags, SocketType, recvmsg, sendmsg, shutdown,
    socketpair,
};
use rustix::{cmsg_space, io as calls};
use serde::{Deserialize, Serialize};

use crate::playback::{Order, Report};

/// Of a message, in bytes. The chapters of a file are cut to fit.
const LONGEST: usize = 128 << 10;

/// One end.
pub struct Wire(OwnedFd);

impl Wire {
    /// Both ends.
    pub fn pair() -> io::Result<(Self, Self)> {
        let (one, other) = socketpair(
            AddressFamily::UNIX,
            SocketType::SEQPACKET,
            SocketFlags::CLOEXEC,
            None,
        )?;
        Ok((Self(one), Self(other)))
    }

    pub fn order(&self, order: Order<File>) -> io::Result<()> {
        let mut file = None;
        let Ok(order) = order.try_map(|it| {
            file = Some(it);
            Ok::<_, Infallible>(())
        });
        self.send(&order, file.as_ref())
    }

    /// `None` once the application is gone.
    pub fn next_order(&self) -> io::Result<Option<Order<File>>> {
        let Some((order, file)) = self.receive::<Order<()>>()? else {
            return Ok(None);
        };
        let without = || io::Error::other("an order came without its file");
        order.try_map(|()| file.ok_or_else(without)).map(Some)
    }

    pub fn report(&self, report: Report) -> io::Result<()> {
        self.send(&report, None)
    }

    /// `None` once the program is gone.
    pub fn next_report(&self) -> io::Result<Option<Report>> {
        Ok(self.receive()?.map(|(report, _)| report))
    }

    /// Nothing more passes: who waits for a message at either end gets none.
    pub fn close(&self) -> io::Result<()> {
        Ok(shutdown(&self.0, Shutdown::Both)?)
    }

    fn send(&self, message: &impl Serialize, file: Option<&File>) -> io::Result<()> {
        let message = serde_json::to_vec(message)?;
        let files = file.map(|it| [it.as_fd()]);
        let mut space = [MaybeUninit::uninit(); cmsg_space!(ScmRights(1))];
        let mut with = SendAncillaryBuffer::new(&mut space);
        if let Some(files) = &files {
            with.push(SendAncillaryMessage::ScmRights(files));
        }
        let message = [IoSlice::new(&message)];
        calls::retry_on_intr(|| sendmsg(&self.0, &message, &mut with, SendFlags::NOSIGNAL))?;
        Ok(())
    }

    fn receive<M: for<'a> Deserialize<'a>>(&self) -> io::Result<Option<(M, Option<File>)>> {
        let mut message = vec![0; LONGEST];
        let mut space = [MaybeUninit::uninit(); cmsg_space!(ScmRights(1))];
        let mut with = RecvAncillaryBuffer::new(&mut space);
        let received = calls::retry_on_intr(|| {
            let into = &mut [IoSliceMut::new(&mut message)];
            recvmsg(&self.0, into, &mut with, RecvFlags::CMSG_CLOEXEC)
        })?;
        if received.bytes == 0 {
            return Ok(None);
        }
        let file = with.drain().find_map(|it| match it {
            RecvAncillaryMessage::ScmRights(mut files) => files.next().map(File::from),
            _ => None,
        });
        Ok(Some((
            serde_json::from_slice(&message[..received.bytes])?,
            file,
        )))
    }
}

impl From<OwnedFd> for Wire {
    fn from(end: OwnedFd) -> Self {
        Self(end)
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
    fn an_order_arrives_with_its_file() -> io::Result<()> {
        let (application, program) = Wire::pair()?;
        let file = File::open("src/wire.rs")?;
        application.order(Order::Open(file, 3, 1.5))?;
        application.order(Order::FollowWith(None))?;
        let Some(Order::Open(mut file, 3, 1.5)) = program.next_order()? else {
            panic!("it is another order");
        };
        let mut content = String::new();
        file.read_to_string(&mut content)?;
        assert_eq!(content, include_str!("wire.rs"));
        assert!(matches!(
            program.next_order()?,
            Some(Order::FollowWith(None))
        ));
        program.report(Report::Reached(3, 2.25))?;
        drop(program);
        assert_eq!(application.next_report()?, Some(Report::Reached(3, 2.25)));
        assert_eq!(application.next_report()?, None);
        Ok(())
    }
}
