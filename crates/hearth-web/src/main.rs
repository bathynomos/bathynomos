//! Shows one page of the web, full screen, until it gives its answer (`protocols/web.md`).

mod webkit;

use std::cell::{Cell, OnceCell};
use std::io::{self, Write as _};
use std::rc::Rc;

use anyhow::{Context, Result};
use glib::MainLoop;
use hearth_engine::unit::init_logging;
use hearth_program::network;
use hearth_web::{Failure, Judgement, Outcome, Request};

use webkit::{Load, View};

/// The page while it shows.
struct Showing {
    request: Request,
    /// Whether a page was ever there.
    has_shown: Cell<bool>,
    /// Whether the one that loads has the answer in its content.
    has_answer: Cell<bool>,
    outcome: OnceCell<Outcome>,
    until_ended: MainLoop,
}

impl Showing {
    fn end(&self, outcome: Outcome) {
        // Only the first counts: a page that is refused also fails to load.
        let _ = self.outcome.set(outcome);
        self.until_ended.quit();
    }

    /// Whether the page at `address` shows.
    fn decide(&self, address: &str) -> bool {
        let judgement = self.request.judge(address);
        self.has_answer.set(judgement == Judgement::HasAnswer);
        match judgement {
            Judgement::Shows | Judgement::HasAnswer => true,
            Judgement::Stays => false,
            Judgement::Ends(outcome) => {
                self.end(outcome);
                false
            }
        }
    }
}

fn main() -> Result<()> {
    init_logging();
    let request: Request = serde_json::from_reader(io::stdin().lock()).context("no request")?;
    let page = request.page.to_string();
    let _network = network::join();
    let showing = Rc::new(Showing {
        request,
        has_shown: Cell::new(false),
        has_answer: Cell::new(false),
        outcome: OnceCell::new(),
        until_ended: MainLoop::new(None, false),
    });

    let view = View::open(&showing.request.language)?;
    let here = Rc::clone(&showing);
    view.connect_decide(move |address| here.decide(address));
    let here = Rc::clone(&showing);
    let read = view.clone();
    view.connect_load(move |load| match load {
        Load::Committed => {
            here.has_shown.set(true);
            if here.has_answer.get() {
                read.hide();
            }
        }
        Load::Finished if here.has_answer.get() => {
            let here = Rc::clone(&here);
            read.read(move |content| here.end(here.request.read(content)));
        }
        Load::Finished => {}
    });
    let here = Rc::clone(&showing);
    view.connect_failed(move || {
        if !here.has_shown.get() {
            here.end(Outcome::Failed(Failure::Unreachable));
        }
    });
    let here = Rc::clone(&showing);
    view.connect_stopped(move || here.end(Outcome::Failed(Failure::Unexpected)));
    let until_ended = showing.until_ended.clone();
    view.connect_closed(move || until_ended.quit());

    view.load(&page);
    showing.until_ended.run();
    if let Some(outcome) = showing.outcome.get() {
        let mut output = io::stdout().lock();
        serde_json::to_writer(&mut output, outcome)?;
        output.write_all(b"\n")?;
    }
    Ok(())
}
