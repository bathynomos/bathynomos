//! Has libmpv draw the pictures of a film where the application finds them.

use std::fs::File;
use std::io;
use std::os::fd::OwnedFd;
use std::sync::mpsc;
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};

use anyhow::Context as _;
use bathynomos_player::film::{Report, Told};
use bathynomos_player::surfaces::Shape;
use bathynomos_player::wire::Wire;
use libmpv2::Mpv;
use tracing::{debug, error, warn};

use crate::chip::Chip;
use crate::memory::Memory;
use crate::renderer::Renderer;

/// Draws until it is dropped, which is before the player ends.
pub struct Screen {
    board: Arc<Board>,
    drawer: Option<JoinHandle<()>>,
}

/// What the thread that draws waits for.
#[derive(Default)]
pub struct Board {
    state: Mutex<State>,
    changed: Condvar,
}

#[derive(Default)]
struct State {
    /// The size that the application asks for, until the surfaces have it.
    asked: Option<(u32, u32)>,
    /// libmpv has something new.
    is_due: bool,
    /// The application looks at those of the last surfaces that are false.
    free: Vec<bool>,
    surfaces: u64,
    is_over: bool,
}

/// Where the pictures are drawn. One thread makes it, uses it and drops it.
pub trait Canvas {
    fn renderer(&self, mpv: &Mpv, board: &Board) -> anyhow::Result<Renderer>;

    /// Makes places for pictures of this shape. Gives what tells the application of them.
    fn fit(&mut self, shape: Shape) -> anyhow::Result<(Told, Vec<OwnedFd>)>;

    fn count(&self) -> usize;

    /// The picture is whole when it returns.
    fn draw(&self, renderer: &Renderer, shape: &Shape, place: usize) -> anyhow::Result<()>;
}

impl Screen {
    /// Tells `wire` of the pictures of what `mpv` plays. Nothing plays before that. The chip
    /// of this render node draws them, or the processor.
    pub fn new(mpv: Arc<Mpv>, wire: Arc<Wire>, chip: Option<String>) -> anyhow::Result<Self> {
        let board = Arc::new(Board::default());
        let (tell, ready) = mpsc::channel();
        let drawer = {
            let board = Arc::clone(&board);
            thread::Builder::new()
                .name("screen".into())
                .spawn(move || {
                    let (mut canvas, renderer, trouble) =
                        match prepare(&mpv, &board, chip.as_deref()) {
                            Ok(prepared) => prepared,
                            Err(error) => return drop(tell.send(Err(error))),
                        };
                    // Whoever made this waits for it.
                    let _ = tell.send(Ok(()));
                    match draw(&mut *canvas, &renderer, &board, &wire) {
                        Err(error) if is_alone(&error) => debug!("nobody watches the film"),
                        Err(error) => {
                            error!("the film is not drawn any more: {error:#}");
                            // The application may have ended meanwhile.
                            let _ = wire.send(&Told::Report(trouble), &[] as &[File]);
                        }
                        Ok(()) => {}
                    }
                    // What draws uses the canvas until it ends, and libmpv wants both to end
                    // before it does.
                    drop(renderer);
                    drop(canvas);
                })?
        };
        ready.recv().context("what draws the film failed")??;
        Ok(Self {
            board,
            drawer: Some(drawer),
        })
    }

    pub fn fit(&self, width: u32, height: u32) {
        let mut state = self.board.lock();
        state.asked = (width > 0 && height > 0).then_some((width, height));
        self.board.changed.notify_one();
    }

    pub fn free(&self, surfaces: u64, place: usize) {
        let mut state = self.board.lock();
        if state.surfaces == surfaces
            && let Some(free) = state.free.get_mut(place)
        {
            *free = true;
            self.board.changed.notify_one();
        }
    }
}

impl Drop for Screen {
    fn drop(&mut self) {
        self.board.lock().is_over = true;
        self.board.changed.notify_one();
        if let Some(drawer) = self.drawer.take()
            && drawer.join().is_err()
        {
            error!("what draws the film failed");
        }
    }
}

impl Board {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// libmpv has something new.
    pub fn tell_due(&self) {
        self.lock().is_due = true;
        self.changed.notify_one();
    }
}

/// With what tells the application that it draws no more.
fn prepare(
    mpv: &Mpv,
    board: &Board,
    chip: Option<&str>,
) -> anyhow::Result<(Box<dyn Canvas>, Renderer, Report)> {
    let on_chip = chip.map(|node| {
        let chip = Chip::open(node)?;
        let renderer = chip.renderer(mpv, board)?;
        anyhow::Ok((Box::new(chip) as Box<dyn Canvas>, renderer, Report::Undrawn))
    });
    match on_chip {
        Some(Ok(prepared)) => return Ok(prepared),
        Some(Err(error)) => warn!("the chip does not draw the film: {error:#}"),
        None => {}
    }
    let memory = Memory::default();
    let renderer = memory.renderer(mpv, board);
    let renderer = renderer.context("libmpv draws nothing")?;
    Ok((Box::new(memory), renderer, Report::Failed))
}

/// What is to be done next.
enum Work {
    /// To draw the picture in this place.
    Draw(usize),
    /// To make surfaces of this size.
    Fit(u32, u32),
    End,
}

/// Waits for it.
fn next(board: &Board, has_surfaces: bool) -> Work {
    let mut state = board.lock();
    loop {
        if state.is_over {
            return Work::End;
        }
        if let Some((width, height)) = state.asked.take() {
            return Work::Fit(width, height);
        }
        let free = state.free.iter().position(|free| *free);
        if let Some(place) = free.filter(|_| state.is_due && has_surfaces) {
            state.is_due = false;
            return Work::Draw(place);
        }
        state = board
            .changed
            .wait(state)
            .unwrap_or_else(PoisonError::into_inner);
    }
}

/// The application has ended.
fn is_alone(error: &anyhow::Error) -> bool {
    let error = error.downcast_ref::<io::Error>();
    error.is_some_and(|error| error.kind() == io::ErrorKind::BrokenPipe)
}

fn draw(
    canvas: &mut dyn Canvas,
    renderer: &Renderer,
    board: &Board,
    wire: &Wire,
) -> anyhow::Result<()> {
    let mut shape: Option<Shape> = None;
    let mut has_drawn = false;
    loop {
        match next(board, shape.is_some()) {
            Work::End => return Ok(()),
            Work::Fit(width, height) => {
                let number = shape.map_or(0, |shape| shape.number) + 1;
                let new = Shape {
                    number,
                    width,
                    height,
                };
                let (told, files) = canvas.fit(new)?;
                wire.send(&told, &files)?;
                shape = Some(new);
                let mut state = board.lock();
                (state.surfaces, state.free) = (number, vec![true; canvas.count()]);
                // The film may be paused: its picture is drawn again at this size.
                state.is_due |= has_drawn;
            }
            Work::Draw(place) => {
                // Something else than a picture may be new.
                let Some(shape) = shape.filter(|_| renderer.has_picture() || has_drawn) else {
                    continue;
                };
                canvas.draw(renderer, &shape, place)?;
                has_drawn = true;
                board.lock().free[place] = false;
                wire.send(&Told::Drawn(place), &[] as &[File])?;
            }
        }
    }
}
