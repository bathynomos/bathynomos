//! A film on the screen: what its program reports and what the viewer does go in, and what
//! the pages show comes out.

use std::io;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::{Duration, Instant};

use bathynomos_controller::buttons::{Button, Device};
use bathynomos_film_core::language::Language;
use bathynomos_film_core::playback::{
    Command, Control, Course, Dial, Next, Order, Playback, Touch,
};
use bathynomos_film_core::thumbnails::{self, Thumbnails};
use bathynomos_film_core::tracks::{Purpose, Taste, Track, Tracks, Wishes, told_by};
use bathynomos_kit::worker::Worker;
use bathynomos_player::film::{self, Height, Opened, Projector, Report};
use bathynomos_player::surfaces::Picture;
use tracing::{error, warn};

use crate::films::{Films, Video};
use crate::reader::FilmReader;
use crate::title::Title;

/// How many episodes follow each other by themselves while the viewer presses nothing: they
/// may sleep.
const MOST_UNATTENDED: u32 = 3;
/// Of pictures that the processor draws: larger ones would come late.
const MOST_PIXELS: f64 = 1920.0 * 1080.0;

/// What comes from other threads, about one film.
pub enum News {
    /// What there is to play; `None` when it is gone.
    Found(Option<Box<Video>>),
    /// Where its intro and its credits are.
    Course(Course),
    Told(Report),
    /// The film is due to be opened again.
    Due,
    Thumbnail(thumbnails::Event),
}

/// What may be shown again.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Change {
    Nothing,
    /// The place in the film only.
    Place,
    /// This picture of the bar is made.
    Thumbnail(usize),
    All,
}

type Tell = Arc<dyn Fn(u64, News) + Send + Sync>;
type Show = Arc<dyn Fn(u64, Picture) + Send + Sync>;

/// Where the films play.
pub struct Cinema {
    films: Arc<Films>,
    reader: Arc<FilmReader>,
    program: PathBuf,
    /// What the viewer reads.
    console: Option<Language>,
    tell: Tell,
    show: Show,
    /// Gives the orders, in order, as a drive may be slow.
    worker: Worker,
    projector: Arc<Mutex<Option<Projector>>>,
    /// The render node of the chip that draws the pages, if the films can be drawn there too.
    chip: Option<String>,
    /// The size in which the films are seen, in pixels.
    size: (f64, f64),
    started: Instant,
    /// Counts the films: what comes about an earlier one is out of date.
    number: u64,
    screening: Option<Screening>,
    /// How many were watched with nobody there, as far as one can tell.
    unattended: u32,
}

/// The film that plays.
pub struct Screening {
    /// What was asked for, until what plays is found.
    title: Title,
    video: Option<Box<Video>>,
    playback: Playback,
    course: Course,
    thumbnails: Arc<Thumbnails>,
    height: Height,
    is_visible: bool,
    has_failed: bool,
}

impl Cinema {
    /// The films play in `program`. Calls `tell` with what has to be given to
    /// [`take`](Self::take), and `show` with the pictures of the film of this number, both
    /// from other threads. Those who watch read the language `console`.
    pub fn new(
        films: Arc<Films>,
        reader: Arc<FilmReader>,
        program: PathBuf,
        console: Option<Language>,
        tell: impl Fn(u64, News) + Send + Sync + 'static,
        show: impl Fn(u64, Picture) + Send + Sync + 'static,
    ) -> io::Result<Self> {
        Ok(Self {
            films,
            reader,
            program,
            console,
            tell: Arc::new(tell),
            show: Arc::new(show),
            worker: Worker::new("cinema")?,
            projector: Arc::default(),
            chip: None,
            size: (0.0, 0.0),
            started: Instant::now(),
            number: 0,
            screening: None,
            unattended: 0,
        })
    }

    pub fn screening(&self) -> Option<&Screening> {
        self.screening.as_ref()
    }

    /// Of the film that plays, or of the last one.
    pub fn number(&self) -> u64 {
        self.number
    }

    /// Plays a title from where the viewer left it.
    pub fn play(&mut self, title: Title) {
        self.unattended = 0;
        self.begin(title);
    }

    fn begin(&mut self, title: Title) {
        self.close();
        self.screening = Some(Screening::new(title.clone()));
        let (films, number, tell) = (Arc::clone(&self.films), self.number, Arc::clone(&self.tell));
        self.worker
            .run(move || tell(number, News::Found(films.video(&title).map(Box::new))));
    }

    /// Nothing plays any more.
    fn close(&mut self) {
        if let Some(mut screening) = self.screening.take() {
            screening.remember_place();
        }
        self.number += 1;
        let projector = Arc::clone(&self.projector);
        self.worker.run(move || *lock(&projector) = None);
    }

    /// Has the program open the film at `position`, in seconds.
    fn open(&self, position: f64) {
        let Some(video) = self.screening.as_ref().and_then(|it| it.video.as_ref()) else {
            return;
        };
        let (number, program) = (self.number, self.program.clone());
        let (tell, show) = (Arc::clone(&self.tell), Arc::clone(&self.show));
        let (reel, projector) = (video.reel(), Arc::clone(&self.projector));
        let (width, height) = self.drawn_size();
        let chip = self.chip.clone();
        self.worker.run(move || {
            let report = Arc::clone(&tell);
            let start = || {
                let (film, subtitles) = (reel.open()?, reel.open_subtitles());
                let projector = Projector::start(
                    &program,
                    chip.as_deref(),
                    move |told| report(number, News::Told(told)),
                    move |picture| show(number, picture),
                )?;
                projector.obey(film::Order::Fit(width, height));
                projector.open(film, subtitles, position)?;
                Ok::<_, io::Error>(projector)
            };
            let started = start().inspect_err(|error| {
                error!(%error, "cannot open the film");
                tell(number, News::Told(Report::Failed));
            });
            *lock(&projector) = started.ok();
        });
    }

    fn order(&self, order: film::Order) {
        let projector = Arc::clone(&self.projector);
        self.worker.run(move || {
            if let Some(projector) = &*lock(&projector) {
                projector.obey(order);
            }
        });
    }

    /// The pictures are seen in this size, in pixels.
    pub fn fit(&mut self, width: f64, height: f64) {
        let before = self.drawn_size();
        self.size = (width, height);
        let (width, height) = self.drawn_size();
        if before != (width, height) {
            self.order(film::Order::Fit(width, height));
        }
    }

    fn drawn_size(&self) -> (u32, u32) {
        let (width, height) = self.size;
        let most = (MOST_PIXELS / (width * height).max(1.0)).sqrt().min(1.0);
        let share = if self.chip.is_some() { 1.0 } else { most };
        let side = |side: f64| (side * share).round().max(0.0) as u32;
        (side(width), side(height))
    }

    /// The pages are drawn by the chip with this render node, which takes pictures that are in
    /// its memory. With `None`, it has refused them: a film that plays is opened again.
    pub fn draw_on(&mut self, chip: Option<String>) -> Change {
        let is_refused = chip.is_none() && self.chip.is_some();
        self.chip = chip;
        if !is_refused {
            return Change::Nothing;
        }
        warn!("the chip does not take the pictures of the film");
        let Some(screening) = self.screening.as_ref().filter(|it| !it.has_failed) else {
            return Change::Nothing;
        };
        if screening.playback.place().is_some() {
            return self.follow(Report::Gone, self.started.elapsed());
        }
        // There is no place to come back to yet.
        if let Some(video) = &screening.video {
            self.open(video.start);
        }
        Change::Nothing
    }

    pub fn press(&mut self, device: Device, button: Button) -> Change {
        if button == Button::Action {
            return self.command(Command::PlayOrPause);
        }
        self.act(|playback, now| playback.press(device, button, now))
    }

    pub fn release(&mut self, device: Device, button: Button) -> Change {
        self.act(|playback, now| playback.release(device, button, now))
    }

    pub fn command(&mut self, command: Command) -> Change {
        self.act(|playback, now| playback.command(command, now))
    }

    pub fn touch(&mut self, touch: Touch) -> Change {
        self.act(|playback, now| playback.touch(touch, now))
    }

    /// Due on every frame while the playback ticks.
    pub fn tick(&mut self) -> Change {
        let Some(screening) = &mut self.screening else {
            return Change::Nothing;
        };
        let before = screening.seen();
        let orders = screening.playback.tick(self.started.elapsed());
        if orders.is_empty() && before == screening.seen() {
            return Change::Nothing;
        }
        self.obey(orders);
        Change::All
    }

    fn act(&mut self, act: impl FnOnce(&mut Playback, Duration) -> Vec<Order>) -> Change {
        let Some(screening) = &mut self.screening else {
            return Change::Nothing;
        };
        let orders = act(&mut screening.playback, self.started.elapsed());
        self.remember_choice();
        self.obey(orders);
        Change::All
    }

    /// Keeps what the viewer has just chosen in a list.
    fn remember_choice(&mut self) {
        let Some(screening) = &mut self.screening else {
            return;
        };
        let choice = screening.playback.tracks().choice();
        let Some(video) = &mut screening.video else {
            return;
        };
        if !screening.playback.is_open() || video.choice == *choice {
            return;
        }
        video.choice.clone_from(choice);
        let (films, title) = (Arc::clone(&self.films), video.title.clone());
        let choice = choice.clone();
        self.worker.run(move || {
            if let Err(error) = films.choose(&title, choice) {
                warn!(%error, "the voices and the subtitles are not kept");
            }
        });
    }

    fn obey(&mut self, orders: Vec<Order>) {
        for order in orders {
            let Some(screening) = &self.screening else {
                return;
            };
            let asked = match order {
                Order::Play => film::Order::Play,
                Order::Pause => film::Order::Pause,
                Order::Seek(position) => film::Order::Seek(position),
                Order::Speak { voice, clear } => film::Order::Speak { voice, clear },
                Order::Subtitles { shown, second } => film::Order::Subtitles { shown, second },
                Order::Next => {
                    self.go_on();
                    return;
                }
                Order::Tune(place) => {
                    let episodes = screening.video.as_ref().map(|video| &video.episodes);
                    match episodes.and_then(|episodes| episodes.get(place)).cloned() {
                        Some(episode) => self.play(episode),
                        None => self.close(),
                    }
                    return;
                }
                Order::Leave => {
                    self.close();
                    return;
                }
            };
            // It takes them once it is open again.
            if !screening.playback.is_away() {
                self.order(asked);
            }
        }
        self.follow_viewer();
    }

    /// The thumbnails around where the viewer looks are made first, and the subtitles keep
    /// clear of what is shown.
    fn follow_viewer(&mut self) {
        let Some(screening) = &mut self.screening else {
            return;
        };
        let playback = &screening.playback;
        let looked_at = playback.target().unwrap_or(playback.position());
        screening.thumbnails.want(looked_at);
        let height = screening.height_of_subtitles();
        if screening.height != height {
            screening.height = height;
            self.order(film::Order::PutSubtitles(height));
        }
    }

    /// Leaves the episode for the one that follows.
    fn go_on(&mut self) {
        let Some(screening) = &self.screening else {
            return;
        };
        let is_attended = screening.playback.attended();
        self.unattended = if is_attended { 0 } else { self.unattended + 1 };
        let next = screening.video.as_ref().and_then(|it| it.next.clone());
        match next {
            Some(next) => self.begin(next),
            None => self.close(),
        }
    }

    /// Takes what [`News`] tells of the film of this number.
    pub fn take(&mut self, number: u64, news: News) -> Change {
        let now = self.started.elapsed();
        let Some(screening) = self.screening.as_mut().filter(|_| self.number == number) else {
            return Change::Nothing;
        };
        match news {
            News::Found(None) => self.fail(),
            News::Found(Some(video)) => {
                let starts = if self.unattended < MOST_UNATTENDED {
                    Next::Alone
                } else {
                    Next::Attended
                };
                screening.course = Course {
                    next: video.next.is_some().then_some(starts),
                    dial: video.current.map(|current| Dial {
                        count: video.episodes.len(),
                        current,
                    }),
                    ..Course::default()
                };
                screening.playback.follows(screening.course.clone());
                let start = video.start;
                let find_course = video.find_course();
                screening.title = video.title.clone();
                screening.video = Some(video);
                self.open(start);
                if let Some(find) = find_course {
                    self.look_for_course(find);
                }
            }
            News::Course(Course { intro, credits, .. }) => {
                let known = screening.course.clone();
                screening.playback.follows(Course {
                    intro,
                    credits,
                    ..known
                });
            }
            News::Due => {
                let place = screening.playback.position();
                self.open(place);
            }
            News::Thumbnail(thumbnails::Event::Opened) => {}
            News::Thumbnail(thumbnails::Event::Made(place)) => return Change::Thumbnail(place),
            News::Told(report) => return self.follow(report, now),
        }
        Change::All
    }

    fn follow(&mut self, report: Report, now: Duration) -> Change {
        let Some(screening) = &mut self.screening else {
            return Change::Nothing;
        };
        match report {
            Report::Opened(opened) => {
                let orders = screening.begin(opened, self.console.clone(), now);
                // Another program may have them elsewhere.
                screening.height = Height::default();
                self.obey(orders);
            }
            Report::Lasts(length) => {
                screening.playback.lasts(length);
                self.make_thumbnails();
            }
            Report::Reached(position) => {
                let before = screening.seen();
                screening.playback.reached(position);
                if let (Some(place), Some(video)) =
                    (screening.playback.due_place(), &mut screening.video)
                {
                    video.follower.keep(place);
                }
                if before == screening.seen() {
                    return Change::Place;
                }
                self.follow_viewer();
            }
            Report::Arrived => {
                screening.playback.arrived(now);
                screening.is_visible = true;
            }
            Report::Starved(is_starved) => screening.playback.starves(is_starved),
            Report::Ended if screening.playback.is_over() => {
                let length = screening.playback.length();
                if let Some(video) = &mut screening.video {
                    video.follower.finish(length);
                }
                if screening.playback.goes_on() {
                    self.go_on();
                } else {
                    self.close();
                }
            }
            Report::Undrawn => return self.draw_on(None),
            Report::Ended | Report::Failed | Report::Gone => self.miss(now),
        }
        Change::All
    }

    /// The film stopped before its end: it is opened again until it goes on.
    fn miss(&mut self, now: Duration) {
        let Some(screening) = &mut self.screening else {
            return;
        };
        let Some(wait) = screening.playback.misses(now) else {
            self.fail();
            return;
        };
        let (number, tell) = (self.number, Arc::clone(&self.tell));
        thread::spawn(move || {
            thread::sleep(wait);
            tell(number, News::Due);
        });
    }

    fn fail(&mut self) {
        if let Some(screening) = &mut self.screening {
            screening.remember_place();
            screening.playback.reset();
            screening.is_visible = false;
            screening.has_failed = true;
        }
        let projector = Arc::clone(&self.projector);
        self.worker.run(move || *lock(&projector) = None);
    }

    /// The film does not wait for it.
    fn look_for_course(&self, find: impl FnOnce() -> Option<Course> + Send + 'static) {
        let (number, tell) = (self.number, Arc::clone(&self.tell));
        let looking = thread::Builder::new().name("course".into());
        let looking = looking.spawn(move || {
            if let Some(course) = find() {
                tell(number, News::Course(course));
            }
        });
        if let Err(error) = looking {
            warn!(%error, "the intro of a film is not looked for");
        }
    }

    fn make_thumbnails(&self) {
        let Some(screening) = &self.screening else {
            return;
        };
        let video = screening.video.as_ref();
        let Some(pictures) = video.and_then(|video| video.thumbnails(&self.reader)) else {
            return;
        };
        let (number, tell) = (self.number, Arc::clone(&self.tell));
        let made = screening
            .thumbnails
            .make(pictures, screening.playback.length(), move |event| {
                tell(number, News::Thumbnail(event))
            });
        if let Err(error) = made {
            error!(%error, "the bar has no thumbnails");
        }
    }
}

/// However the window closes.
impl Drop for Cinema {
    fn drop(&mut self) {
        if let Some(screening) = &mut self.screening {
            screening.remember_place();
        }
    }
}

fn lock<T>(shared: &Mutex<T>) -> MutexGuard<'_, T> {
    shared.lock().unwrap_or_else(PoisonError::into_inner)
}

impl Screening {
    fn new(title: Title) -> Self {
        Self {
            title,
            video: None,
            playback: Playback::default(),
            course: Course::default(),
            thumbnails: Arc::default(),
            height: Height::default(),
            is_visible: false,
            has_failed: false,
        }
    }

    /// The film, or the episode.
    pub fn title(&self) -> &Title {
        &self.title
    }

    /// The one that follows.
    pub fn next(&self) -> Option<&Title> {
        self.video.as_ref()?.next.as_ref()
    }

    pub fn episodes(&self) -> &[Title] {
        self.video.as_ref().map_or(&[], |video| &video.episodes)
    }

    pub fn playback(&self) -> &Playback {
        &self.playback
    }

    pub fn thumbnails(&self) -> &Arc<Thumbnails> {
        &self.thumbnails
    }

    /// The film has a picture.
    pub fn is_visible(&self) -> bool {
        self.is_visible
    }

    pub fn has_failed(&self) -> bool {
        self.has_failed
    }

    /// The film is open, maybe again.
    fn begin(&mut self, opened: Opened, console: Option<Language>, now: Duration) -> Vec<Order> {
        if self.playback.is_away() {
            return self.playback.reopened();
        }
        let Some(video) = &self.video else {
            return Vec::new();
        };
        let wishes = Wishes {
            console,
            original: video.original.clone(),
            taste: Taste::default(),
            choice: video.choice.clone(),
        };
        let voices = opened.voices.into_iter().map(|it| track(it, false));
        let subtitles = opened.subtitles.into_iter().map(|told| {
            let file = told.file.and_then(|file| video.subtitles.get(file));
            let mut track = track(told, true);
            if let Some(file) = file {
                file.describe(&mut track);
                track.file = Some(file.location.clone());
            }
            track
        });
        let tracks = Tracks::new(voices.collect(), subtitles.collect(), wishes);
        let start = video.start;
        self.playback
            .opened(start, opened.seekable, opened.scenes, tracks, now)
    }

    /// Keeps the place of a film that is left, unless only its credits are.
    fn remember_place(&mut self) {
        let Some(video) = &mut self.video else {
            return;
        };
        if self.playback.is_watched() {
            video.follower.finish(self.playback.length());
        } else if let Some(place) = self.playback.place() {
            video.follower.keep(place);
        }
    }

    /// What time alone changes over the film.
    fn seen(&self) -> impl PartialEq + use<> {
        let playback = &self.playback;
        (
            (playback.target(), playback.mark()),
            (playback.focus(), playback.open_list(), playback.chosen()),
            (playback.offer(), playback.is_in_intro()),
            (playback.skipped(), playback.awaits_tap()),
            playback.is_late(),
        )
    }

    fn height_of_subtitles(&self) -> Height {
        let playback = &self.playback;
        if playback.target().is_some() {
            Height::Hidden
        } else if playback.open_list().is_some() || playback.chosen().is_some() {
            Height::Top
        } else if playback.focus().is_some() || playback.paused() || playback.offer().is_some() {
            Height::Middle
        } else {
            Height::Bottom
        }
    }

    /// The buttons under the bar, and the one that has the focus: `None` for the bar.
    pub fn focus(&self) -> (Vec<Control>, Option<usize>) {
        let controls = self.playback.controls();
        let focus = self.playback.focus();
        let place = controls.iter().position(|it| Some(*it) == focus);
        (controls, place)
    }
}

/// A track as the lists take it.
fn track(told: film::Track, are_subtitles: bool) -> Track {
    let (purpose, is_forced) = told_by(&told.title);
    Track {
        id: told.id,
        language: Language::read(&told.language),
        purpose: if told.is_for_impaired {
            Purpose::Impaired
        } else {
            purpose
        },
        title: told.title,
        is_forced: are_subtitles && (told.is_forced || is_forced),
        is_default: told.is_default,
        channels: told.channels,
        lines: told.lines.and_then(|it| it.try_into().ok()),
        is_partial: false,
        is_drawn: told.is_drawn,
        file: None,
    }
}

#[cfg(test)]
mod tests {
    use std::error::Error;
    use std::fs::{self, File};
    use std::sync::mpsc::{self, Receiver};

    use super::*;
    use crate::source::Source as _;
    use crate::title::Id;

    const PATIENCE: Duration = Duration::from_secs(20);

    struct Viewer {
        cinema: Cinema,
        news: Receiver<(u64, News)>,
        films: Arc<Films>,
    }

    /// Someone in front of a series of two episodes, which no program plays: the test tells
    /// what it would.
    fn viewer(directory: &std::path::Path) -> Result<Viewer, Box<dyn Error>> {
        let root = directory.join("drive");
        let season = root.join("Lighthouse/Season 1");
        fs::create_dir_all(&season)?;
        for file in ["Lighthouse S01E01.mkv", "Lighthouse S01E02.mkv"] {
            File::create(season.join(file))?.set_len(1 << 20)?;
        }
        File::create(season.join("Lighthouse S01E01.fr.srt"))?;
        let nowhere = directory.join("nowhere");
        let reader = Arc::new(FilmReader::new(nowhere.clone()));
        let state = directory.join("state");
        let films = Films::new(Arc::clone(&reader) as _, &state, None, None)?;
        films.show(&[root]);
        let films = Arc::new(films);
        let (tell, news) = mpsc::channel();
        let tell = move |number, news| {
            // The program that is not there fails: the test tells better.
            if !matches!(news, News::Told(_)) {
                drop(tell.send((number, news)));
            }
        };
        let console = Language::read("fr");
        let show = |_, _| {};
        let cinema = Cinema::new(Arc::clone(&films), reader, nowhere, console, tell, show)?;
        Ok(Viewer {
            cinema,
            news,
            films,
        })
    }

    impl Viewer {
        fn tell(&mut self, report: Report) -> Change {
            let number = self.cinema.number();
            self.cinema.take(number, News::Told(report))
        }

        /// The film that was asked for is found, and shows its first picture.
        fn watch(&mut self) -> Result<(), Box<dyn Error>> {
            let (number, news) = self.news.recv_timeout(PATIENCE)?;
            assert_eq!(self.cinema.take(number, news), Change::All);
            let subtitles = film::Track {
                id: 1,
                file: Some(0),
                ..film::Track::default()
            };
            self.tell(Report::Opened(Opened {
                seekable: true,
                subtitles: vec![subtitles],
                ..Opened::default()
            }));
            self.tell(Report::Lasts(1000.0));
            self.tell(Report::Arrived);
            Ok(())
        }

        fn watches(&self) -> Option<Id> {
            Some(self.cinema.screening()?.title().id.clone())
        }
    }

    #[test]
    fn an_episode_is_left_where_it_was_and_followed_by_the_next() -> Result<(), Box<dyn Error>> {
        let directory = tempfile::tempdir()?;
        let mut viewer = viewer(directory.path())?;
        let held = viewer.films.collection().held;
        let series = held.first().ok_or("there is no series")?;
        viewer.cinema.play(series.clone());
        viewer.watch()?;
        let screening = viewer.cinema.screening().ok_or("nothing plays")?;
        let first = screening.title().clone();
        assert!(matches!(first.id, Id::Episode(_)));
        assert!(screening.is_visible() && screening.next().is_some());
        // The file beside it tells its language.
        assert_eq!(screening.playback().tracks().shown(), Some(1));

        viewer.tell(Report::Reached(400.0));
        viewer.cinema.touch(Touch::Back);
        assert!(viewer.cinema.screening().is_none());
        let started = viewer.films.collection().started;
        assert_eq!(started.first().map(|it| &it.id), Some(&first.id));
        let video = viewer.films.video(series).ok_or("it is gone")?;
        assert_eq!(video.start, 400.0);
        // What was on its way is for nobody.
        assert_eq!(viewer.tell(Report::Reached(500.0)), Change::Nothing);

        viewer.cinema.play(series.clone());
        viewer.watch()?;
        viewer.tell(Report::Reached(999.9));
        viewer.tell(Report::Ended);
        let second = viewer.watches();
        assert!(second.is_some() && second != Some(first.id));
        viewer.watch()?;
        assert!(
            viewer
                .cinema
                .screening()
                .is_some_and(|it| it.next().is_none())
        );
        viewer.tell(Report::Reached(999.9));
        viewer.tell(Report::Ended);
        assert_eq!(viewer.watches(), None);
        Ok(())
    }

    #[test]
    fn a_film_that_the_chip_stops_drawing_is_opened_without_it() -> Result<(), Box<dyn Error>> {
        let directory = tempfile::tempdir()?;
        let mut viewer = viewer(directory.path())?;
        viewer.cinema.draw_on(Some("/dev/dri/renderD128".into()));
        let held = viewer.films.collection().held;
        viewer.cinema.play(held[0].clone());
        let (number, found) = viewer.news.recv_timeout(PATIENCE)?;
        viewer.cinema.take(number, found);
        // Before it shows anything.
        viewer.tell(Report::Undrawn);
        assert!(viewer.cinema.chip.is_none());
        let screening = viewer.cinema.screening().ok_or("it was left")?;
        assert!(!screening.has_failed());

        viewer.cinema.draw_on(Some("/dev/dri/renderD128".into()));
        viewer.cinema.play(held[0].clone());
        viewer.watch()?;
        viewer.tell(Report::Undrawn);
        let (_, due) = viewer.news.recv_timeout(PATIENCE)?;
        assert!(matches!(due, News::Due));
        Ok(())
    }

    #[test]
    fn a_film_whose_program_fails_is_opened_again_then_given_up() -> Result<(), Box<dyn Error>> {
        let directory = tempfile::tempdir()?;
        let mut viewer = viewer(directory.path())?;
        let held = viewer.films.collection().held;
        viewer.cinema.play(held[0].clone());
        viewer.watch()?;
        viewer.tell(Report::Reached(400.0));
        viewer.tell(Report::Gone);
        let (number, due) = viewer.news.recv_timeout(PATIENCE)?;
        assert!(matches!(due, News::Due));
        viewer.cinema.take(number, due);
        viewer.tell(Report::Opened(Opened::default()));
        // It fails at the same place.
        viewer.tell(Report::Gone);
        let screening = viewer.cinema.screening().ok_or("it was left")?;
        assert!(screening.has_failed() && !screening.is_visible());
        viewer.cinema.touch(Touch::Back);
        assert_eq!(viewer.watches(), None);
        let video = viewer.films.video(&held[0]).ok_or("it is gone")?;
        assert_eq!(video.start, 400.0);
        Ok(())
    }
}
