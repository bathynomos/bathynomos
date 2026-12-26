//! What an app that goes on behind other programs says it plays, as the
//! interface is told: at a bounded pace, whatever the app says, and with its
//! cover, however long that takes to read.

use std::time::{Duration, Instant};

use async_io::Timer;
use blocking::Task;
use futures_util::future::{self, Either};
use futures_util::stream::{self, Fuse};
use futures_util::{Stream, StreamExt};
use hearth_games::MediaStatus;

use crate::covers::MusicCover;

/// Between two changes, those that come meanwhile being told as one.
const INTERVAL: Duration = Duration::from_millis(100);
/// How long a change waits for its cover, which can be on a drive that no longer
/// answers. It is told without it then, and again once the cover is read.
const COVER_PATIENCE: Duration = Duration::from_millis(500);

/// Follows what the app `said`. `read` gives the picture of what plays, empty
/// without one; it may block. Each status has, in place of the revision of its
/// cover, the number that `cover` gives the picture.
pub fn follow<S, R>(said: S, cover: MusicCover, read: R) -> impl Stream<Item = MediaStatus>
where
    S: Stream<Item = MediaStatus> + Unpin,
    R: Fn() -> Vec<u8> + Clone + Send + 'static,
{
    let playing = NowPlaying {
        said: said.fuse(),
        cover,
        read,
        reading: None,
        last: MediaStatus::default(),
        due: Instant::now(),
    };
    stream::unfold(playing, |mut playing| async move {
        let status = playing.next().await?;
        Some((status, playing))
    })
}

struct NowPlaying<S, R> {
    said: Fuse<S>,
    cover: MusicCover,
    read: R,
    /// The picture of a revision that is being read. There is one at a time, so
    /// that a drive that does not answer holds up one thread.
    reading: Option<Task<(u32, Vec<u8>)>>,
    /// What the app said last.
    last: MediaStatus,
    /// When the next change may be told.
    due: Instant,
}

impl<S, R> NowPlaying<S, R>
where
    S: Stream<Item = MediaStatus> + Unpin,
    R: Fn() -> Vec<u8> + Clone + Send + 'static,
{
    async fn next(&mut self) -> Option<MediaStatus> {
        let said = self.said.next();
        match &mut self.reading {
            None => self.last = said.await?,
            Some(reading) => match future::select(said, reading).await {
                Either::Left((status, _)) => self.last = status?,
                Either::Right(((revision, image), _)) => self.keep(revision, image),
            },
        }
        while let Some(Some(status)) = until(self.due, self.said.next()).await {
            self.last = status;
        }
        let revision = self.last.cover_revision;
        until(Instant::now() + COVER_PATIENCE, self.read_cover(revision)).await;
        self.due = Instant::now() + INTERVAL;
        let is_read = self.cover.is(revision);
        Some(MediaStatus {
            cover_revision: if is_read { self.cover.number() } else { 0 },
            ..self.last.clone()
        })
    }

    async fn read_cover(&mut self, revision: u32) {
        if revision == 0 {
            self.cover.forget();
        }
        while !self.cover.is(revision) {
            let reading = self.reading.get_or_insert_with(|| {
                let read = self.read.clone();
                blocking::unblock(move || (revision, read()))
            });
            let (revision, image) = reading.await;
            self.keep(revision, image);
        }
    }

    fn keep(&mut self, revision: u32, image: Vec<u8>) {
        self.reading = None;
        self.cover.keep(revision, image);
    }
}

/// What `future` gives before `deadline`.
async fn until<F: Future>(deadline: Instant, future: F) -> Option<F::Output> {
    let future = std::pin::pin!(future);
    match future::select(Timer::at(deadline), future).await {
        Either::Left(_) => None,
        Either::Right((output, _)) => Some(output),
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::sync::{Arc, Mutex, PoisonError, mpsc};

    use futures_util::stream::FusedStream;

    use super::*;

    fn song(title: u32, cover_revision: u32) -> MediaStatus {
        MediaStatus {
            title: title.to_string(),
            cover_revision,
            ..MediaStatus::default()
        }
    }

    /// What `playing` tells next, which it has to do before long.
    fn next(playing: &mut (impl FusedStream<Item = MediaStatus> + Unpin)) -> Option<MediaStatus> {
        let limit = Instant::now() + Duration::from_secs(10);
        async_io::block_on(until(limit, playing.next())).flatten()
    }

    #[test]
    fn an_app_that_does_not_stop_talking_is_told_of_at_a_pace() {
        let said = stream::iter((0..100_000).map(|title| song(title, 0)));
        let playing = follow(said, MusicCover::default(), Vec::new);
        let started = Instant::now();
        let told: Vec<_> = async_io::block_on(playing.collect());
        let most = started.elapsed().as_millis() / INTERVAL.as_millis() + 2;
        assert!(told.len() as u128 <= most, "{} times", told.len());
        assert_eq!(told.first(), Some(&song(0, 0)), "at once");
        assert_eq!(told.last(), Some(&song(99_999, 0)));
    }

    #[test]
    fn a_cover_that_cannot_be_read_yet_holds_up_nothing_else() {
        let (sender, said) = async_channel::unbounded();
        let (drive, answers) = mpsc::channel::<Vec<u8>>();
        let answers = Arc::new(Mutex::new(answers));
        let reads = Arc::new(AtomicU32::new(0));
        let counted = Arc::clone(&reads);
        let cover = MusicCover::default();
        let playing = follow(Box::pin(said), cover.clone(), move || {
            counted.fetch_add(1, Ordering::Relaxed);
            let answers = answers.lock().unwrap_or_else(PoisonError::into_inner);
            answers.recv().unwrap_or_default()
        });
        let mut playing = Box::pin(playing.fuse());

        for title in 1..=3 {
            assert!(sender.try_send(song(title, title)).is_ok());
            assert_eq!(next(&mut playing), Some(song(title, 0)));
        }
        assert_eq!(reads.load(Ordering::Relaxed), 1, "one at a time");

        for image in [1, 3] {
            assert!(drive.send(vec![image]).is_ok());
        }
        let told = next(&mut playing);
        assert_eq!(told, Some(song(3, cover.number())), "with its cover");
        assert_ne!(cover.number(), 0);
        assert!(cover.is(3));
        drop(sender);
        assert_eq!(next(&mut playing), None);
    }
}
