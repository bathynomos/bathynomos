//! The course of the tests, and what each input does to it. No Qt and no
//! system here: the effects are carried out by the caller.

use std::time::Duration;

use bathynomos_design::bridge::{ControllerButton as Place, Direction};
use bathynomos_shell_client::{Axis, Button};
use serde::Serialize;

use crate::sticks::{Stick, Sticks};

/// How long a screen waits for the player before the tests go on without them.
const WELCOME: Duration = Duration::from_secs(60);
const LOOK: Duration = Duration::from_secs(45);
const LISTEN: Duration = Duration::from_secs(20);
const FEEL: Duration = Duration::from_secs(20);
const CONTROLLER: Duration = Duration::from_secs(30);
const PRESS: Duration = Duration::from_secs(10);
const SLEEP: Duration = Duration::from_secs(30);
/// Before the machine sleeps, for the report to be on the drive: two rounds of
/// `bathynomos-report`, since one may be under way.
const RECORD: Duration = Duration::from_secs(12);
const END: Duration = Duration::from_secs(15);
/// How long the scene of the start shows before the shell takes over.
const LEAVE: Duration = Duration::from_secs(1);
/// When the tests end in any case, as with a controller that comes and goes,
/// but for a sleep that started.
/// The unit's `TimeoutStartSec` is longer.
const LIMIT: Duration = Duration::from_secs(9 * 60);
/// How long the radios have to hear something, beside the other tests.
const RECEIVE: Duration = Duration::from_secs(45);
/// From the start of a sound, or of a vibration, to the next one.
const REPEAT: Duration = Duration::from_secs(3);
/// A press this soon after a screen came was meant for the one before.
const SETTLE: Duration = Duration::from_millis(500);
/// The controls in a row that a controller never heard from leaves unanswered
/// before the rest is given up.
const UNANSWERED: usize = 4;

/// How long a right answer waits for another one that comes with it: two
/// buttons that answer to one press.
const TOGETHER: Duration = Duration::from_millis(50);

/// How far a trigger goes to count as pressed, where it counts as let go, and
/// how far it goes to count as moved at all.
const PULLED: f64 = 0.9;
const RELEASED: f64 = 0.5;
const TOUCHED: f64 = 0.1;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Verdict {
    Passed,
    Failed,
    /// Nothing answered in time, or the test was never reached.
    Blocked,
    /// There is nothing to test, as on a controller without motors.
    NotApplicable,
}

/// What the player presses or turns.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Control {
    Button(Place),
    Stick(Stick),
}

/// The controls tested: the ones that some controllers lack after the others,
/// and HOME at the end, since the raw input stops for a moment after it.
pub const CONTROLS: [Control; 19] = [
    Control::Button(Place::BottomButton),
    Control::Button(Place::RightButton),
    Control::Button(Place::LeftButton),
    Control::Button(Place::TopButton),
    Control::Button(Place::DpadUpButton),
    Control::Button(Place::DpadDownButton),
    Control::Button(Place::DpadLeftButton),
    Control::Button(Place::DpadRightButton),
    Control::Button(Place::SelectButton),
    Control::Button(Place::StartButton),
    Control::Button(Place::L1Button),
    Control::Button(Place::R1Button),
    Control::Button(Place::L2Button),
    Control::Button(Place::R2Button),
    Control::Stick(Stick::Left),
    Control::Stick(Stick::Right),
    Control::Button(Place::L3Button),
    Control::Button(Place::R3Button),
    Control::Button(Place::HomeButton),
];

impl Control {
    /// Its name in the report.
    fn name(self) -> &'static str {
        match self {
            Self::Stick(Stick::Left) => "left-stick",
            Self::Stick(Stick::Right) => "right-stick",
            Self::Button(place) => match place {
                Place::BottomButton => "bottom",
                Place::RightButton => "right",
                Place::TopButton => "top",
                Place::LeftButton => "left",
                Place::L1Button => "l1",
                Place::R1Button => "r1",
                Place::L2Button => "l2",
                Place::R2Button => "r2",
                Place::L3Button => "l3",
                Place::R3Button => "r3",
                Place::SelectButton => "select",
                Place::StartButton => "start",
                Place::DpadUpButton => "dpad-up",
                Place::DpadDownButton => "dpad-down",
                Place::DpadLeftButton => "dpad-left",
                Place::DpadRightButton => "dpad-right",
                Place::HomeButton => "home",
                _ => "unknown",
            },
        }
    }
}

/// What the machine receives with, beside the tests of the player.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Radio {
    Wifi,
    Bluetooth,
}

/// What became of a search with a radio.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Reception {
    /// Nothing, so far: there may be nothing around.
    #[default]
    Nothing,
    /// The system knows of no such radio.
    Absent,
    /// It cannot be turned on, or cannot search.
    Refused,
    /// It hears a network or a device.
    Heard,
}

const RADIOS: [Radio; 2] = [Radio::Wifi, Radio::Bluetooth];

impl Radio {
    /// Its name in the report.
    fn name(self) -> &'static str {
        match self {
            Self::Wifi => "wifi",
            Self::Bluetooth => "bluetooth",
        }
    }
}

/// The places of the outcomes after those of the picture and of each speaker.
const VIBRATION: usize = 3;
const BEFORE_CONTROLS: usize = 4;
const BEFORE_RADIOS: usize = BEFORE_CONTROLS + CONTROLS.len();
const SLEEP_OUTCOME: usize = BEFORE_RADIOS + RADIOS.len();
const BEFORE_CORNERS: usize = SLEEP_OUTCOME + 1;

/// The corners of the screen to touch, clockwise.
pub const CORNERS: [Corner; 4] = [
    Corner {
        right: false,
        bottom: false,
    },
    Corner {
        right: true,
        bottom: false,
    },
    Corner {
        right: true,
        bottom: true,
    },
    Corner {
        right: false,
        bottom: true,
    },
];
/// How much of the width and of the height, from a corner, belongs to its mark,
/// which is in the middle of that, above the hints on a small screen.
const CORNER: f64 = 0.4;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Corner {
    right: bool,
    bottom: bool,
}

impl Corner {
    /// The nearest one to a place, in fractions of the width and the height, and
    /// whether the place belongs to its mark.
    fn at(x: f64, y: f64) -> (Self, bool) {
        let (right, bottom) = (x > 0.5, y > 0.5);
        let from = |place: f64, far: bool| if far { 1.0 - place } else { place };
        let on_mark = from(x, right).max(from(y, bottom)) <= CORNER;
        (Self { right, bottom }, on_mark)
    }

    /// The middle of its mark, in fractions of the width and the height.
    pub fn mark(self) -> (f64, f64) {
        let place = |far: bool| {
            if far {
                1.0 - CORNER / 2.0
            } else {
                CORNER / 2.0
            }
        };
        (place(self.right), place(self.bottom))
    }

    /// Its name in the report.
    fn name(self) -> &'static str {
        match (self.bottom, self.right) {
            (false, false) => "top-left",
            (false, true) => "top-right",
            (true, true) => "bottom-right",
            (true, false) => "bottom-left",
        }
    }
}

/// What became of one test, as the report tells it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Outcome {
    pub test: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub part: Option<&'static str>,
    pub verdict: Verdict,
    /// The controller tested, as the kernel names it.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub controller: Option<String>,
    /// What answered instead: other controls, where a sound was heard, or the
    /// corners where a touch was seen, "beside" near the right one.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub answered: Vec<&'static str>,
    /// The sides that a stick was pushed to, in their order, when it did not go
    /// around as asked.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub sides: Vec<&'static str>,
    /// How far a trigger that did not go to its end went, in percent.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub percent: Option<u8>,
}

impl Outcome {
    fn blocked(test: &'static str, part: Option<&'static str>) -> Self {
        Self {
            test,
            part,
            verdict: Verdict::Blocked,
            controller: None,
            answered: Vec::new(),
            sides: Vec::new(),
            percent: None,
        }
    }
}

/// Every test, from the start: the ones that a crash cuts off stay blocked.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Report {
    /// Whether the tests came to their end.
    pub finished: bool,
    /// The picture, the left and the right speaker, the vibration, [`CONTROLS`],
    /// the radios, sleep, then [`CORNERS`].
    pub outcomes: Vec<Outcome>,
}

impl Default for Report {
    fn default() -> Self {
        let controls = CONTROLS.map(|control| Outcome::blocked("controls", Some(control.name())));
        let radios = RADIOS.map(|radio| Outcome::blocked("radio", Some(radio.name())));
        Self {
            finished: false,
            outcomes: std::iter::once(Outcome::blocked("picture", None))
                .chain(["left", "right"].map(|side| Outcome::blocked("sound", Some(side))))
                .chain([Outcome::blocked("vibration", None)])
                .chain(controls)
                .chain(radios)
                .chain([Outcome::blocked("sleep", None)])
                .chain(CORNERS.map(|corner| Outcome::blocked("touch", Some(corner.name()))))
                .collect(),
        }
    }
}

/// A connected controller. Two of the same model have the same name.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Controller {
    pub id: u32,
    pub name: String,
    pub vibrates: bool,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Input {
    /// Time went on; it comes several times each second.
    Tick,
    Pressed {
        button: Button,
        /// The controller it was pressed on; none for a keyboard.
        controller: Option<u32>,
    },
    /// The controllers connected.
    Controllers(Vec<Controller>),
    /// Whether the screen of the tests is a touch screen.
    TouchScreen(bool),
    /// A finger landed there, in fractions of the width and the height.
    Touched {
        x: f64,
        y: f64,
    },
    /// The raw input starts, with every stick and trigger at rest.
    Started,
    RawPress(Place),
    RawAxis(Axis, f64),
    /// The search with a radio, which goes on from the start.
    Received(Radio, Reception),
    /// Whether the machine can sleep.
    CanSleep(bool),
    /// It is awake again, unless the kernel gave its sleep up.
    Woke {
        slept: bool,
    },
    /// The system does not put it to sleep.
    SleepRefused,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Effect {
    /// This one of the outcomes is known.
    Judged(usize),
    /// The tests came to their end.
    Finished,
    /// Play a sound on one side.
    Sound {
        right: bool,
    },
    /// Ask for the raw input of this controller, unless it is under way.
    StartInput(u32),
    StopInput,
    /// Have this controller vibrate for a moment.
    Vibrate(u32),
    /// The search with this radio is over.
    EndSearch(Radio),
    /// Put the machine to sleep.
    Sleep,
    /// Leave the place to the shell.
    Leave,
    /// The focused element was pressed, and acts.
    Press,
    /// A press that had nowhere to go.
    Boundary(Direction),
}

/// What is on the screen.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub enum Scene {
    #[default]
    Welcome,
    /// The test pattern, and whether it looks as described.
    Picture,
    /// A sound on one side, again and again, and where it is heard.
    Sound {
        right: bool,
    },
    /// The controller used last vibrates, again and again, and whether that is
    /// felt. It stays the one tested whichever answers.
    Vibration,
    /// This one of [`CORNERS`].
    Touch(usize),
    /// The controller tested is not connected, to go on with this one of
    /// [`CONTROLS`].
    NoController(usize),
    /// This one of [`CONTROLS`].
    Control(usize),
    /// The machine is about to sleep, if the player wants.
    Sleep,
    /// The report of a machine that never wakes is written.
    FallingAsleep,
    /// The machine sleeps, or is about to.
    Asleep,
    /// Whether it woke as it was.
    Awake,
    End,
    /// The scene of the start, which the shell goes on from.
    Leaving,
}

/// The answers about the picture, the vibration and the wake: yes or no.
const YES_OR_NO: [Verdict; 2] = [Verdict::Passed, Verdict::Failed];
/// The answers about a sound: where it is heard, or nowhere.
const PLACES: [&str; 4] = ["left", "both", "right", ""];

/// A trigger of the controller.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct Trigger {
    /// Where it is.
    value: f64,
    pressed: bool,
    /// The farthest it went since the last control was asked for.
    farthest: f64,
}

/// The search with a radio, until it is judged.
#[derive(Debug, Default, Clone, Copy, PartialEq)]
struct Search {
    reception: Reception,
    judged: bool,
}

#[derive(Debug, Default, Clone, PartialEq)]
pub struct SelfTest {
    pub scene: Scene,
    /// The place on the screen of the focused answer. The last one comes first:
    /// a press before the question is read passes nothing.
    pub answer: usize,
    /// Whether the control, or the corner, is asked for again, since another one
    /// answered.
    pub again: bool,
    now: Duration,
    /// When the scene came, or the control was asked for again.
    since: Duration,
    /// When the last sound or vibration started.
    played: Duration,
    controllers: Vec<Controller>,
    report: Report,
    /// The controller used last.
    last_used: Option<u32>,
    /// The controller tested, which may have gone.
    tested: Option<Controller>,
    /// Whether it sent anything.
    heard: bool,
    sticks: Sticks,
    /// The left and the right one.
    triggers: [Trigger; 2],
    /// When the control asked for answered, which passes once nothing else did
    /// at the same press.
    right_answer: Option<Duration>,
    /// What answered instead of the control asked for.
    answered: Vec<&'static str>,
    /// The controls in a row that got no answer.
    unanswered: usize,
    /// The search with each of [`RADIOS`].
    searches: [Search; 2],
    can_sleep: bool,
    touch_screen: bool,
    /// Whether the machine slept before it woke.
    slept: bool,
}

impl SelfTest {
    pub fn report(&self) -> &Report {
        &self.report
    }

    /// How long the scene still waits.
    pub fn left(&self) -> Duration {
        (self.since + self.scene.patience()).saturating_sub(self.now)
    }

    /// Whether a controller is connected.
    pub fn any_connected(&self) -> bool {
        !self.controllers.is_empty()
    }

    /// `now` is the time since the program started.
    pub fn handle(&mut self, now: Duration, input: Input) -> Vec<Effect> {
        self.now = now;
        let mut effects = self.pass();
        effects.extend(match input {
            Input::Tick if self.now >= RECEIVE => {
                let mut effects = self.judge_radios();
                effects.extend(self.tick());
                effects
            }
            Input::Tick => self.tick(),
            Input::Controllers(controllers) => self.follow_controllers(controllers),
            Input::TouchScreen(present) => {
                self.touch_screen = present;
                match self.scene {
                    Scene::Touch(place) if !present => {
                        let mut effects = vec![self.record_touch(place, Verdict::Blocked)];
                        effects.extend(self.ask(0));
                        effects
                    }
                    // Its driver was late: it is there, and nobody touched it.
                    _ if present => self.set_corners(Verdict::NotApplicable, Verdict::Blocked),
                    _ => Vec::new(),
                }
            }
            Input::Touched { x, y } => self.touch(x, y),
            Input::Started => {
                self.sticks = Sticks::default();
                self.triggers = [Trigger::default(); 2];
                Vec::new()
            }
            Input::Pressed { button, controller } => {
                self.last_used = controller.or(self.last_used);
                match self.scene {
                    Scene::Control(place) => self.press_at_control(place, button, controller),
                    Scene::FallingAsleep | Scene::Asleep | Scene::Leaving => Vec::new(),
                    _ if self.settling() => Vec::new(),
                    Scene::NoController(place) if self.any_connected() => self.ask(place),
                    _ => self.press(button),
                }
            }
            Input::RawPress(place) => self.pressed(Control::Button(place)),
            Input::RawAxis(axis, value) => self.moved(axis, value),
            Input::Received(radio, reception) => self.receive(radio, reception),
            Input::CanSleep(can_sleep) => {
                self.can_sleep = can_sleep;
                if can_sleep {
                    Vec::new()
                } else {
                    self.judge_sleep(Verdict::NotApplicable)
                }
            }
            Input::Woke { slept } => {
                self.slept = slept;
                self.show(Scene::Awake)
            }
            Input::SleepRefused => self.end_sleep(Verdict::Failed),
        });
        effects
    }

    fn settling(&self) -> bool {
        self.now < self.since + SETTLE
    }

    fn tick(&mut self) -> Vec<Effect> {
        let started = matches!(
            self.scene,
            Scene::FallingAsleep | Scene::Asleep | Scene::Awake | Scene::End | Scene::Leaving
        );
        if self.now >= LIMIT && !started {
            return self.finish();
        }
        if self.left() > Duration::ZERO {
            return match self.scene {
                Scene::Sound { .. } | Scene::Vibration if self.now >= self.played + REPEAT => {
                    self.play()
                }
                _ => Vec::new(),
            };
        }
        match self.scene {
            Scene::Welcome => self.show(Scene::Picture),
            Scene::Picture => self.judge_picture(Verdict::Blocked),
            Scene::Sound { right } => self.judge_sound(right, Verdict::Blocked, ""),
            Scene::Vibration => self.judge_vibration(Verdict::Blocked),
            // Nobody is there to touch the others.
            Scene::Touch(0) if self.answered.is_empty() => self.ask(0),
            Scene::Touch(place) => self.judge_touch(place, Verdict::Blocked),
            Scene::NoController(_) => self.finish(),
            // It answered in time.
            Scene::Control(_) if self.right_answer.is_some() => Vec::new(),
            Scene::Control(place) => self.end_control(place),
            Scene::Sleep => self.end_sleep(Verdict::Blocked),
            Scene::FallingAsleep => self.show(Scene::Asleep),
            // logind tells when it is over.
            Scene::Asleep => Vec::new(),
            Scene::Awake => self.end_sleep(Verdict::Failed),
            Scene::End => self.show(Scene::Leaving),
            Scene::Leaving => vec![Effect::Leave],
        }
    }

    fn follow_controllers(&mut self, controllers: Vec<Controller>) -> Vec<Effect> {
        let before = std::mem::replace(&mut self.controllers, controllers);
        let is_tested = |controller: &&Controller| match &self.tested {
            Some(tested) => {
                controller.name == tested.name
                    && before.iter().all(|other| other.id != controller.id)
            }
            None => true,
        };
        match self.scene {
            Scene::NoController(place) => {
                // One that comes back has another id.
                let back = self.controllers.iter().find(is_tested).cloned();
                back.map_or_else(Vec::new, |controller| self.start_on(controller, place))
            }
            Scene::Control(place) => match &self.tested {
                Some(tested) if self.controllers.iter().any(|other| other.id == tested.id) => {
                    vec![Effect::StartInput(tested.id)]
                }
                _ => self.show(Scene::NoController(place)),
            },
            Scene::Vibration if self.vibrating().is_none() => {
                self.judge_vibration(Verdict::Blocked)
            }
            _ => Vec::new(),
        }
    }

    /// The controller used last, or else the first one.
    fn in_hand(&self) -> Option<&Controller> {
        let used = |controller: &&Controller| Some(controller.id) == self.last_used;
        let mut controllers = self.controllers.iter();
        controllers.clone().find(used).or(controllers.next())
    }

    /// The controller tested, while it can vibrate.
    fn vibrating(&self) -> Option<&Controller> {
        let tested = self.tested.as_ref()?;
        let mut controllers = self.controllers.iter();
        controllers.find(|controller| controller.id == tested.id && controller.vibrates)
    }

    fn ask_vibration(&mut self) -> Vec<Effect> {
        self.tested = self.in_hand().cloned();
        match &self.tested {
            Some(controller) if controller.vibrates => self.show(Scene::Vibration),
            Some(_) => self.judge_vibration(Verdict::NotApplicable),
            None => self.judge_vibration(Verdict::Blocked),
        }
    }

    /// Plays the sound of the scene, or has the controller vibrate.
    fn play(&mut self) -> Vec<Effect> {
        self.played = self.now;
        let effect = match self.scene {
            Scene::Sound { right } => Some(Effect::Sound { right }),
            Scene::Vibration => self
                .vibrating()
                .map(|controller| Effect::Vibrate(controller.id)),
            _ => None,
        };
        effect.into_iter().collect()
    }

    /// Asks for this one of [`CONTROLS`], on the controller in hand.
    fn ask(&mut self, place: usize) -> Vec<Effect> {
        match self.in_hand() {
            Some(controller) => self.start_on(controller.clone(), place),
            None => self.show(Scene::NoController(place)),
        }
    }

    /// Asks for this one of [`CONTROLS`], on this controller. What another one
    /// answered is not held against it.
    fn start_on(&mut self, controller: Controller, place: usize) -> Vec<Effect> {
        if self.tested.as_ref().map(|tested| tested.id) != Some(controller.id) {
            self.heard = false;
            self.unanswered = 0;
        }
        self.tested = Some(controller);
        self.show(Scene::Control(place))
    }

    /// While the raw input is under way, the controller tested presses only
    /// HOME and the quick button.
    fn press_at_control(
        &mut self,
        place: usize,
        button: Button,
        controller: Option<u32>,
    ) -> Vec<Effect> {
        let tested = self.tested.as_ref().map(|tested| tested.id);
        match (controller, button) {
            (Some(id), _) if Some(id) != tested => {
                // The player holds another controller than the one listened to.
                if self.heard {
                    Vec::new()
                } else {
                    self.ask(place)
                }
            }
            (None, _) => Vec::new(),
            (Some(_), Button::Home) => self.pressed(Control::Button(Place::HomeButton)),
            (Some(_), Button::Quick) => self.answer_otherwise(place, "quick"),
            // The raw input ended by itself.
            (Some(id), _) => vec![Effect::StartInput(id)],
        }
    }

    fn press(&mut self, button: Button) -> Vec<Effect> {
        let mut effects = vec![Effect::Press];
        match (self.scene, button) {
            (Scene::Welcome, Button::Accept) => effects.extend(self.show(Scene::Picture)),
            (Scene::End, Button::Accept) => effects.extend(self.show(Scene::Leaving)),
            (Scene::Picture, Button::Accept) => {
                effects.extend(self.judge_picture(YES_OR_NO[self.answer]));
            }
            (Scene::Vibration, Button::Accept) => {
                effects.extend(self.judge_vibration(YES_OR_NO[self.answer]));
            }
            (Scene::Touch(place), Button::Accept) => {
                effects.extend(self.judge_touch(place, Verdict::Failed));
            }
            // Failed until the player tells that all is well: a machine that never
            // wakes leaves that, or one that wakes without a picture. The radios
            // take a while to be back.
            (Scene::Sleep, Button::Accept) => {
                effects.extend(self.judge_radios());
                effects.extend(self.judge_sleep(Verdict::Failed));
                effects.extend(self.show(Scene::FallingAsleep));
            }
            (Scene::Awake, Button::Accept) => {
                effects.extend(self.end_sleep(if self.slept {
                    YES_OR_NO[self.answer]
                } else {
                    Verdict::Failed
                }));
            }
            (Scene::Sound { right }, Button::Accept) => {
                let heard = PLACES[self.answer];
                let verdict = if heard == side(right) {
                    Verdict::Passed
                } else {
                    Verdict::Failed
                };
                effects.extend(self.judge_sound(right, verdict, heard));
            }
            (scene, Button::Right) if self.answer + 1 < scene.answers() => {
                self.answer += 1;
                return Vec::new();
            }
            (_, Button::Left) if self.answer > 0 => {
                self.answer -= 1;
                return Vec::new();
            }
            _ => {
                return vec![Effect::Boundary(match button {
                    Button::Up => Direction::Up,
                    Button::Down => Direction::Down,
                    Button::Left => Direction::Left,
                    Button::Right => Direction::Right,
                    _ => Direction::InPlace,
                })];
            }
        }
        effects
    }

    /// A button or a trigger of the controller tested was pressed.
    fn pressed(&mut self, control: Control) -> Vec<Effect> {
        match self.scene {
            Scene::Control(place) if CONTROLS[place] == control && !self.settling() => {
                self.heard = true;
                self.right_answer.get_or_insert(self.now);
                Vec::new()
            }
            Scene::Control(place) => self.answer_otherwise(place, control.name()),
            _ => Vec::new(),
        }
    }

    /// Passes the control asked for, once it answered alone.
    fn pass(&mut self) -> Vec<Effect> {
        match (self.scene, self.right_answer) {
            (Scene::Control(place), Some(at)) if self.now >= at + TOGETHER => {
                self.judge_control(place, Verdict::Passed)
            }
            _ => Vec::new(),
        }
    }

    /// Another control than the one asked for answered.
    fn answer_otherwise(&mut self, place: usize, name: &'static str) -> Vec<Effect> {
        self.heard = true;
        if self.settling() {
            return Vec::new();
        }
        self.note(name);
        // A stick is easily pressed in while it is turned.
        if matches!(CONTROLS[place], Control::Stick(_)) {
            return Vec::new();
        }
        self.ask_again(place)
    }

    /// A slip of the player, or a control that acts as another. Asked again,
    /// the player uses the right one, so the next answer tells which.
    fn ask_again(&mut self, place: usize) -> Vec<Effect> {
        if self.again {
            return self.judge_control(place, Verdict::Failed);
        }
        self.again = true;
        self.since = self.now;
        self.right_answer = None;
        self.sticks.start_again();
        Vec::new()
    }

    fn note(&mut self, name: &'static str) {
        if !self.answered.contains(&name) {
            self.answered.push(name);
        }
    }

    fn moved(&mut self, axis: Axis, value: f64) -> Vec<Effect> {
        match axis {
            Axis::L2 => return self.pull(0, Place::L2Button, value),
            Axis::R2 => return self.pull(1, Place::R2Button, value),
            _ => {}
        }
        let (Scene::Control(place), Some(stick)) = (self.scene, self.sticks.follow(axis, value))
        else {
            return Vec::new();
        };
        if self.sticks.moved(stick) {
            self.heard = true;
        }
        match CONTROLS[place] {
            Control::Stick(asked) if asked == stick => {
                return match self.sticks.turned(stick) {
                    Some(true) => self.judge_control(place, Verdict::Passed),
                    Some(false) => self.ask_again(place),
                    None => Vec::new(),
                };
            }
            // The other stick, or one that acts as the directional buttons.
            Control::Stick(_)
            | Control::Button(
                Place::DpadUpButton
                | Place::DpadDownButton
                | Place::DpadLeftButton
                | Place::DpadRightButton,
            ) if self.sticks.moved(stick) => self.note(Control::Stick(stick).name()),
            _ => {}
        }
        Vec::new()
    }

    /// A trigger moved: pressed once it goes far enough, until it comes back.
    fn pull(&mut self, trigger: usize, place: Place, value: f64) -> Vec<Effect> {
        let trigger = &mut self.triggers[trigger];
        trigger.value = value;
        trigger.farthest = trigger.farthest.max(value);
        let pressed = value >= if trigger.pressed { RELEASED } else { PULLED };
        if std::mem::replace(&mut trigger.pressed, pressed) || !pressed {
            return Vec::new();
        }
        self.pressed(Control::Button(place))
    }

    fn judge_picture(&mut self, verdict: Verdict) -> Vec<Effect> {
        self.report.outcomes[0].verdict = verdict;
        let mut effects = vec![Effect::Judged(0)];
        effects.extend(self.show(Scene::Sound { right: false }));
        effects
    }

    /// `heard` is where the player heard the sound, empty for nowhere.
    fn judge_sound(&mut self, right: bool, verdict: Verdict, heard: &'static str) -> Vec<Effect> {
        let place = 1 + usize::from(right);
        let outcome = &mut self.report.outcomes[place];
        outcome.verdict = verdict;
        if verdict == Verdict::Failed && !heard.is_empty() {
            outcome.answered.push(heard);
        }
        let mut effects = vec![Effect::Judged(place)];
        effects.extend(if right {
            self.ask_vibration()
        } else {
            self.show(Scene::Sound { right: true })
        });
        effects
    }

    fn judge_vibration(&mut self, verdict: Verdict) -> Vec<Effect> {
        let outcome = &mut self.report.outcomes[VIBRATION];
        outcome.verdict = verdict;
        outcome.controller = self.tested.as_ref().map(|tested| tested.name.clone());
        let mut effects = vec![Effect::Judged(VIBRATION)];
        if self.touch_screen {
            effects.extend(self.show(Scene::Touch(0)));
            return effects;
        }
        effects.extend(self.set_corners(Verdict::Blocked, Verdict::NotApplicable));
        effects.extend(self.ask(0));
        effects
    }

    /// Gives the corners that have the verdict `from` the verdict `to`.
    fn set_corners(&mut self, from: Verdict, to: Verdict) -> Vec<Effect> {
        let mut effects = Vec::new();
        let outcomes = self.report.outcomes.iter_mut().enumerate();
        for (place, outcome) in outcomes.skip(BEFORE_CORNERS).take(CORNERS.len()) {
            if outcome.verdict == from {
                outcome.verdict = to;
                effects.push(Effect::Judged(place));
            }
        }
        effects
    }

    /// Elsewhere than on the mark, the same corner is asked for again, once.
    fn touch(&mut self, x: f64, y: f64) -> Vec<Effect> {
        let Scene::Touch(place) = self.scene else {
            return Vec::new();
        };
        if self.settling() {
            return Vec::new();
        }
        match Corner::at(x, y) {
            (corner, true) if corner == CORNERS[place] => {
                return self.judge_touch(place, Verdict::Passed);
            }
            (corner, false) if corner == CORNERS[place] => self.note("beside"),
            (corner, _) => self.note(corner.name()),
        }
        if self.again {
            return self.judge_touch(place, Verdict::Failed);
        }
        self.again = true;
        self.since = self.now;
        Vec::new()
    }

    /// A corner that was touched, elsewhere than on its mark, fails.
    fn record_touch(&mut self, place: usize, verdict: Verdict) -> Effect {
        let outcome = &mut self.report.outcomes[BEFORE_CORNERS + place];
        outcome.answered = std::mem::take(&mut self.answered);
        outcome.verdict = match verdict {
            Verdict::Blocked if !outcome.answered.is_empty() => Verdict::Failed,
            verdict => verdict,
        };
        Effect::Judged(BEFORE_CORNERS + place)
    }

    fn judge_touch(&mut self, place: usize, verdict: Verdict) -> Vec<Effect> {
        let mut effects = vec![self.record_touch(place, verdict)];
        effects.extend(if place + 1 < CORNERS.len() {
            self.show(Scene::Touch(place + 1))
        } else {
            self.ask(0)
        });
        effects
    }

    /// The time of this control is up.
    fn end_control(&mut self, place: usize) -> Vec<Effect> {
        let partly = match CONTROLS[place] {
            Control::Stick(stick) => {
                self.again || self.sticks.moved(stick) || self.sticks.held(stick)
            }
            Control::Button(button) => self
                .trigger(button)
                .is_some_and(|trigger| trigger.farthest >= TOUCHED),
        };
        if partly || !self.answered.is_empty() {
            return self.judge_control(place, Verdict::Failed);
        }
        self.unanswered += 1;
        if self.unanswered >= UNANSWERED && !self.heard {
            return self.end_controls();
        }
        self.judge_control(place, Verdict::Blocked)
    }

    fn trigger(&self, button: Place) -> Option<Trigger> {
        match button {
            Place::L2Button => Some(self.triggers[0]),
            Place::R2Button => Some(self.triggers[1]),
            _ => None,
        }
    }

    fn judge_control(&mut self, place: usize, verdict: Verdict) -> Vec<Effect> {
        let (mut sides, mut percent) = (Vec::new(), None);
        if verdict == Verdict::Failed {
            match CONTROLS[place] {
                Control::Stick(stick) => sides = self.sticks.sides(stick).to_vec(),
                Control::Button(button) => {
                    percent = self
                        .trigger(button)
                        .map(|trigger| (trigger.farthest * 100.0) as u8);
                }
            }
        }
        let outcome = BEFORE_CONTROLS + place;
        self.report.outcomes[outcome] = Outcome {
            verdict,
            controller: self.tested.as_ref().map(|tested| tested.name.clone()),
            answered: std::mem::take(&mut self.answered),
            sides,
            percent,
            ..Outcome::blocked("controls", Some(CONTROLS[place].name()))
        };
        let mut effects = vec![Effect::Judged(outcome)];
        effects.extend(if place + 1 < CONTROLS.len() {
            self.show(Scene::Control(place + 1))
        } else {
            self.end_controls()
        });
        effects
    }

    fn end_controls(&mut self) -> Vec<Effect> {
        if self.can_sleep {
            self.show(Scene::Sleep)
        } else {
            self.finish()
        }
    }

    fn judge_sleep(&mut self, verdict: Verdict) -> Vec<Effect> {
        self.report.outcomes[SLEEP_OUTCOME].verdict = verdict;
        vec![Effect::Judged(SLEEP_OUTCOME)]
    }

    fn end_sleep(&mut self, verdict: Verdict) -> Vec<Effect> {
        let mut effects = self.judge_sleep(verdict);
        effects.extend(self.finish());
        effects
    }

    /// The first thing that a radio hears passes it.
    fn receive(&mut self, radio: Radio, reception: Reception) -> Vec<Effect> {
        let place = radio as usize;
        self.searches[place].reception = reception;
        if reception == Reception::Heard {
            self.judge_radio(place)
        } else {
            Vec::new()
        }
    }

    fn judge_radios(&mut self) -> Vec<Effect> {
        (0..RADIOS.len())
            .flat_map(|place| self.judge_radio(place))
            .collect()
    }

    /// Judges this one of [`RADIOS`] by what it received, once.
    fn judge_radio(&mut self, place: usize) -> Vec<Effect> {
        let search = &mut self.searches[place];
        if std::mem::replace(&mut search.judged, true) {
            return Vec::new();
        }
        self.report.outcomes[BEFORE_RADIOS + place].verdict = match search.reception {
            Reception::Nothing => Verdict::Blocked,
            Reception::Absent => Verdict::NotApplicable,
            Reception::Refused => Verdict::Failed,
            Reception::Heard => Verdict::Passed,
        };
        vec![
            Effect::Judged(BEFORE_RADIOS + place),
            Effect::EndSearch(RADIOS[place]),
        ]
    }

    /// Goes to the end: the tests not reached stay blocked.
    fn finish(&mut self) -> Vec<Effect> {
        let mut effects = self.judge_radios();
        self.report.finished = true;
        effects.push(Effect::Finished);
        effects.extend(self.show(Scene::End));
        effects
    }

    fn show(&mut self, scene: Scene) -> Vec<Effect> {
        let before = std::mem::replace(&mut self.scene, scene);
        self.since = self.now;
        self.answer = scene.answers().saturating_sub(1);
        self.again = false;
        self.right_answer = None;
        self.answered.clear();
        self.sticks.start_again();
        for trigger in &mut self.triggers {
            trigger.farthest = trigger.value;
        }
        match (before, scene) {
            // Again at each one, in case it ended.
            (_, Scene::Control(_)) => {
                let tested = self.tested.iter();
                tested.map(|tested| Effect::StartInput(tested.id)).collect()
            }
            (Scene::Control(_), _) => vec![Effect::StopInput],
            (_, Scene::Asleep) => vec![Effect::Sleep],
            _ => self.play(),
        }
    }
}

/// The name in [`PLACES`] of the side that a sound plays on.
fn side(right: bool) -> &'static str {
    if right { "right" } else { "left" }
}

impl Scene {
    /// How many answers it offers.
    fn answers(self) -> usize {
        match self {
            Self::Picture | Self::Vibration | Self::Awake => YES_OR_NO.len(),
            Self::Sound { .. } => PLACES.len(),
            _ => 0,
        }
    }

    fn patience(self) -> Duration {
        match self {
            Self::Welcome => WELCOME,
            Self::Picture => LOOK,
            Self::Sound { .. } => LISTEN,
            Self::Vibration => FEEL,
            Self::NoController(_) => CONTROLLER,
            Self::Touch(_) | Self::Control(_) => PRESS,
            Self::Sleep => SLEEP,
            Self::FallingAsleep => RECORD,
            Self::Asleep => Duration::ZERO,
            Self::Awake => LOOK,
            Self::End => END,
            Self::Leaving => LEAVE,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The tests, and the time in them.
    #[derive(Default)]
    struct Run {
        test: SelfTest,
        now: Duration,
    }

    const BUILT_IN: (u32, &str) = (0, "Built in");
    const PAD: (u32, &str) = (1, "Pad");
    /// The same, or another one like it.
    const PAD_AGAIN: (u32, &str) = (2, "Pad");

    impl Run {
        fn handle(&mut self, input: Input) -> Vec<Effect> {
            self.test.handle(self.now, input)
        }

        fn wait(&mut self, time: Duration) -> Vec<Effect> {
            self.now += time;
            self.handle(Input::Tick)
        }

        fn receive(&mut self, radio: Radio, reception: Reception) -> Vec<Effect> {
            self.handle(Input::Received(radio, reception))
        }

        fn press_on(&mut self, (id, _): (u32, &str), button: Button) -> Vec<Effect> {
            self.wait(SETTLE);
            let controller = Some(id);
            self.handle(Input::Pressed { button, controller })
        }

        fn press(&mut self, button: Button) -> Vec<Effect> {
            self.press_on(PAD, button)
        }

        /// At this control, with a controller beside the built-in one.
        fn at(control: Control) -> Self {
            let mut run = Self::default();
            run.connect(&[BUILT_IN, PAD]);
            run.press(Button::Accept);
            run.press(Button::Left);
            run.press(Button::Accept);
            run.hear(3);
            assert!(run.hear(1).contains(&Effect::Vibrate(PAD.0)));
            let effects = run.hear(1);
            assert!(effects.contains(&Effect::StartInput(PAD.0)), "{effects:?}");
            for before in CONTROLS.into_iter().take_while(|before| *before != control) {
                run.answer(before);
            }
            assert_eq!(run.test.scene, Scene::Control(position(control)));
            run
        }

        /// Chooses the answer this far on the left of the last one.
        fn hear(&mut self, place: usize) -> Vec<Effect> {
            for _ in 0..place {
                assert!(self.press(Button::Left).is_empty());
            }
            self.press(Button::Accept)
        }

        fn connect(&mut self, controllers: &[(u32, &str)]) -> Vec<Effect> {
            let controllers = controllers.iter().map(|&(id, name)| Controller {
                id,
                name: name.to_owned(),
                vibrates: name == PAD.1,
            });
            self.handle(Input::Controllers(controllers.collect()))
        }

        /// Uses this control, and returns what became of it.
        fn answer(&mut self, control: Control) -> Vec<Effect> {
            self.wait(SETTLE);
            let mut effects = match control {
                Control::Button(Place::HomeButton) => self.press(Button::Home),
                Control::Button(Place::L2Button) => self.pull(Axis::L2, 1.0),
                Control::Button(Place::R2Button) => self.pull(Axis::R2, 1.0),
                Control::Button(place) => self.handle(Input::RawPress(place)),
                Control::Stick(stick) => self.turn(stick),
            };
            effects.extend(self.wait(TOGETHER));
            effects
        }

        fn pull(&mut self, trigger: Axis, value: f64) -> Vec<Effect> {
            let effects = self.handle(Input::RawAxis(trigger, value));
            self.handle(Input::RawAxis(trigger, 0.0));
            effects
        }

        fn turn(&mut self, stick: Stick) -> Vec<Effect> {
            let (x, y) = match stick {
                Stick::Left => (Axis::LeftX, Axis::LeftY),
                Stick::Right => (Axis::RightX, Axis::RightY),
            };
            let mut effects = Vec::new();
            for (to_x, to_y) in [(0.0, -1.0), (1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, 0.0)] {
                effects.extend(self.handle(Input::RawAxis(x, 0.0)));
                effects.extend(self.handle(Input::RawAxis(y, to_y)));
                effects.extend(self.handle(Input::RawAxis(x, to_x)));
            }
            effects
        }

        fn outcome(&self, control: Control) -> &Outcome {
            &self.test.report.outcomes[BEFORE_CONTROLS + position(control)]
        }

        fn verdicts(&self) -> Vec<Verdict> {
            let outcomes = self.test.report.outcomes.iter();
            outcomes.map(|outcome| outcome.verdict).collect()
        }
    }

    fn position(control: Control) -> usize {
        let before = CONTROLS.into_iter().take_while(|other| *other != control);
        before.count()
    }

    const BOTTOM: Control = Control::Button(Place::BottomButton);
    const RIGHT: Control = Control::Button(Place::RightButton);
    const L2: Control = Control::Button(Place::L2Button);
    const HOME: Control = Control::Button(Place::HomeButton);
    const LEFT_STICK: Control = Control::Stick(Stick::Left);

    #[test]
    fn a_player_who_answers_everything_passes_every_test() {
        let mut run = Run::at(BOTTOM);
        for (place, control) in CONTROLS.into_iter().enumerate() {
            assert!(!run.test.report.finished);
            assert_eq!(
                run.answer(control)[0],
                Effect::Judged(BEFORE_CONTROLS + place),
                "{control:?}"
            );
        }
        assert_eq!(
            run.verdicts()[..BEFORE_RADIOS],
            [Verdict::Passed; BEFORE_RADIOS]
        );
        assert_eq!(run.outcome(HOME).controller.as_deref(), Some("Pad"));
        assert!(run.test.report.finished);
        assert_eq!(run.test.scene, Scene::End);
        assert_eq!(run.press(Button::Accept), [Effect::Press]);
        assert_eq!(run.wait(LEAVE), [Effect::Leave]);
    }

    #[test]
    fn without_an_answer_everything_is_blocked_and_the_shell_still_comes() {
        for controllers in [&[][..], &[PAD]] {
            let mut run = Run::default();
            run.connect(controllers);
            let mut waited = 0;
            while !run.wait(Duration::from_secs(1)).contains(&Effect::Leave) {
                waited += 1;
                assert!(waited < 240, "still at {:?}", run.test.scene);
            }
            // Without a touch screen.
            let mut expected = [Verdict::Blocked; BEFORE_CORNERS + CORNERS.len()];
            expected[BEFORE_CORNERS..].fill(Verdict::NotApplicable);
            assert_eq!(run.verdicts(), expected);
            assert!(run.test.report.finished);
        }
    }

    #[test]
    fn a_controller_whose_raw_input_is_silent_still_leads_to_sleep() {
        let mut run = Run::default();
        run.handle(Input::CanSleep(true));
        run.connect(&[PAD]);
        let mut waited = 0;
        while run.test.scene != Scene::Sleep {
            run.wait(Duration::from_secs(1));
            waited += 1;
            assert!(waited < 240, "still at {:?}", run.test.scene);
        }
        assert!(!run.test.report.finished);
        run.wait(SLEEP);
        assert_eq!(run.test.scene, Scene::End);
        assert_eq!(run.verdicts()[SLEEP_OUTCOME], Verdict::Blocked);
    }

    #[test]
    fn a_radio_passes_as_soon_as_it_hears_something() {
        let mut run = Run::default();
        assert!(run.receive(Radio::Bluetooth, Reception::Absent).is_empty());
        let judged = [
            Effect::Judged(BEFORE_RADIOS + 1),
            Effect::EndSearch(Radio::Bluetooth),
        ];
        assert_eq!(run.receive(Radio::Bluetooth, Reception::Heard), judged);
        assert!(run.receive(Radio::Bluetooth, Reception::Heard).is_empty());
        assert_eq!(
            run.verdicts()[BEFORE_RADIOS..SLEEP_OUTCOME],
            [Verdict::Blocked, Verdict::Passed]
        );
    }

    #[test]
    fn a_radio_that_hears_nothing_in_time_is_told_by_what_it_lacks() {
        for (reception, verdict) in [
            (Reception::Nothing, Verdict::Blocked),
            (Reception::Absent, Verdict::NotApplicable),
            (Reception::Refused, Verdict::Failed),
        ] {
            let mut run = Run::default();
            run.receive(Radio::Wifi, reception);
            let effects = run.wait(RECEIVE);
            assert!(effects.contains(&Effect::EndSearch(Radio::Wifi)));
            assert_eq!(run.verdicts()[BEFORE_RADIOS], verdict);
            assert!(run.wait(PRESS).is_empty());
        }
    }

    #[test]
    fn the_radios_are_judged_before_a_quick_player_reaches_the_end() {
        let mut run = Run::at(BOTTOM);
        run.receive(Radio::Wifi, Reception::Absent);
        for control in CONTROLS {
            run.answer(control);
        }
        assert!(run.now < RECEIVE);
        assert!(run.test.report.finished);
        assert_eq!(run.verdicts()[BEFORE_RADIOS], Verdict::NotApplicable);
    }

    impl Run {
        /// On a machine that can sleep, whose player accepts it.
        fn falling_asleep() -> Self {
            let mut run = Run::at(HOME);
            assert!(run.handle(Input::CanSleep(true)).is_empty());
            run.answer(HOME);
            assert_eq!(run.test.scene, Scene::Sleep);
            run.press(Button::Accept);
            run
        }

        fn sleep(&self) -> &Outcome {
            &self.test.report.outcomes[SLEEP_OUTCOME]
        }
    }

    #[test]
    fn a_machine_that_never_wakes_leaves_a_failure_on_the_drive() {
        let mut run = Run::falling_asleep();
        assert_eq!(run.sleep().verdict, Verdict::Failed);
        assert!(run.wait(RECORD / 2).is_empty());
        assert_eq!(run.wait(RECORD / 2), [Effect::Sleep]);
        // Asked once, however long the clock says that it takes.
        assert!(run.press(Button::Accept).is_empty());
        assert!(run.wait(LIMIT).is_empty());
        assert_eq!(run.sleep().verdict, Verdict::Failed);
    }

    #[test]
    fn a_sleep_passes_only_when_the_player_tells_that_the_machine_woke() {
        for (slept, answer, verdict) in [
            (true, Some(1), Verdict::Passed),
            (true, Some(0), Verdict::Failed),
            // Without a picture or a controller.
            (true, None, Verdict::Failed),
            // The kernel gave up.
            (false, Some(1), Verdict::Failed),
        ] {
            let mut run = Run::falling_asleep();
            run.wait(RECORD);
            run.handle(Input::Woke { slept });
            match answer {
                Some(place) => run.hear(place),
                None => run.wait(LOOK),
            };
            assert_eq!(run.sleep().verdict, verdict, "{slept} {answer:?}");
            assert_eq!(run.test.scene, Scene::End);
        }
    }

    #[test]
    fn the_radios_are_judged_before_the_sleep_that_stops_them() {
        let mut run = Run::falling_asleep();
        let judged = run.verdicts();
        run.receive(Radio::Wifi, Reception::Refused);
        run.wait(RECEIVE);
        assert_eq!(run.verdicts(), judged);
    }

    #[test]
    fn a_machine_that_cannot_sleep_is_not_asked_to() {
        let mut run = Run::at(HOME);
        run.handle(Input::CanSleep(false));
        assert_eq!(run.sleep().verdict, Verdict::NotApplicable);
        run.answer(HOME);
        assert_eq!(run.test.scene, Scene::End);
    }

    #[test]
    fn a_sleep_that_is_refused_fails() {
        let mut run = Run::falling_asleep();
        run.wait(RECORD);
        run.handle(Input::SleepRefused);
        assert_eq!(run.sleep().verdict, Verdict::Failed);
        assert_eq!(run.test.scene, Scene::End);
    }

    impl Run {
        /// On a touch screen, at its first corner.
        fn touching() -> Self {
            let mut run = Run::default();
            run.handle(Input::TouchScreen(true));
            run.connect(&[PAD]);
            for _ in 0..5 {
                run.press(Button::Accept);
            }
            assert_eq!(run.test.scene, Scene::Touch(0));
            run
        }

        fn touch(&mut self, x: f64, y: f64) {
            self.wait(SETTLE);
            self.handle(Input::Touched { x, y });
        }

        fn corners(&self) -> Vec<(Verdict, &[&str])> {
            let corners = self.test.report.outcomes[BEFORE_CORNERS..].iter();
            corners
                .map(|outcome| (outcome.verdict, &outcome.answered[..]))
                .collect()
        }
    }

    #[test]
    fn a_touch_screen_passes_corner_by_corner() {
        let mut run = Run::touching();
        for (x, y) in [(0.1, 0.1), (0.9, 0.2), (0.76, 0.99), (0.0, 1.0)] {
            run.touch(x, y);
        }
        assert_eq!(run.corners(), [(Verdict::Passed, &[][..]); 4]);
        assert_eq!(run.test.scene, Scene::Control(0));
    }

    #[test]
    fn a_touch_screen_that_is_mirrored_or_off_fails_and_tells_where() {
        let mut run = Run::touching();
        run.touch(0.9, 0.1);
        assert!(run.test.again);
        run.touch(0.9, 0.1);
        run.touch(0.55, 0.1);
        // Nothing more comes.
        run.wait(PRESS);
        // A slip, then the mark.
        run.touch(0.1, 0.1);
        run.touch(0.9, 0.9);
        // The player tells that it does not answer.
        run.press(Button::Accept);
        assert_eq!(
            run.corners(),
            [
                (Verdict::Failed, &["top-right"][..]),
                (Verdict::Failed, &["beside"]),
                (Verdict::Passed, &["top-left"]),
                (Verdict::Failed, &[]),
            ]
        );
    }

    #[test]
    fn a_touch_screen_that_nobody_touches_is_asked_for_once() {
        let mut run = Run::touching();
        run.wait(PRESS);
        assert_eq!(run.corners(), [(Verdict::Blocked, &[][..]); 4]);
        assert_eq!(run.test.scene, Scene::Control(0));
    }

    #[test]
    fn a_touch_screen_that_goes_does_not_hold_the_tests() {
        let mut run = Run::touching();
        run.touch(0.9, 0.1);
        run.handle(Input::TouchScreen(false));
        assert_eq!(run.test.scene, Scene::Control(0));
        let mut expected = [(Verdict::Blocked, &[][..]); 4];
        expected[0] = (Verdict::Failed, &["top-right"]);
        assert_eq!(run.corners(), expected);
    }

    #[test]
    fn a_touch_screen_that_comes_late_is_told_as_there() {
        let mut run = Run::default();
        run.connect(&[PAD]);
        for _ in 0..5 {
            run.press(Button::Accept);
        }
        assert_eq!(run.corners(), [(Verdict::NotApplicable, &[][..]); 4]);
        let judged = run.handle(Input::TouchScreen(true));
        assert_eq!(judged.len(), CORNERS.len());
        assert_eq!(run.corners(), [(Verdict::Blocked, &[][..]); 4]);
    }

    #[test]
    fn each_mark_is_on_its_corner() {
        for corner in CORNERS {
            let (x, y) = corner.mark();
            assert_eq!(Corner::at(x, y), (corner, true));
        }
    }

    #[test]
    fn a_picture_passes_only_when_the_player_chooses_so() {
        let mut run = Run::default();
        run.press(Button::Accept);
        assert_eq!(
            run.press(Button::Right),
            [Effect::Boundary(Direction::Right)]
        );
        assert_eq!(
            run.press(Button::Accept)[..2],
            [Effect::Press, Effect::Judged(0)]
        );
        assert_eq!(run.verdicts()[0], Verdict::Failed);
        assert_eq!(run.test.scene, Scene::Sound { right: false });
    }

    #[test]
    fn a_sound_plays_until_the_player_tells_where() {
        let mut run = Run::default();
        run.press(Button::Accept);
        let (left, right) = (
            Effect::Sound { right: false },
            Effect::Sound { right: true },
        );
        assert!(run.press(Button::Accept).contains(&left));
        assert!(run.wait(REPEAT / 2).is_empty());
        assert_eq!(run.wait(REPEAT / 2), [left]);
        // On the other side, then nowhere.
        assert!(run.hear(1).contains(&right));
        run.hear(0);
        assert_eq!(run.verdicts()[1..3], [Verdict::Failed; 2]);
        assert_eq!(run.test.report.outcomes[1].answered, ["right"]);
        assert!(run.test.report.outcomes[2].answered.is_empty());
        assert_eq!(run.test.scene, Scene::NoController(0));
    }

    #[test]
    fn the_controller_in_hand_vibrates_until_the_player_answers() {
        let mut run = Run::default();
        run.connect(&[BUILT_IN, PAD]);
        for _ in 0..3 {
            run.press(Button::Accept);
        }
        let vibrates = Effect::Vibrate(PAD.0);
        assert!(run.press(Button::Accept).contains(&vibrates));
        assert_eq!(run.wait(REPEAT), [vibrates]);
        run.press(Button::Accept);
        let outcome = &run.test.report.outcomes[VIBRATION];
        assert_eq!(outcome.verdict, Verdict::Failed);
        assert_eq!(outcome.controller.as_deref(), Some(PAD.1));
        assert_eq!(run.test.scene, Scene::Control(0));
    }

    #[test]
    fn a_controller_without_motors_is_not_asked_to_vibrate() {
        let mut run = Run::default();
        run.connect(&[BUILT_IN, PAD]);
        for _ in 0..4 {
            run.press_on(BUILT_IN, Button::Accept);
        }
        assert_eq!(run.test.scene, Scene::Control(0));
        assert_eq!(run.verdicts()[VIBRATION], Verdict::NotApplicable);
    }

    #[test]
    fn the_controller_that_vibrates_is_the_one_told_whichever_answers() {
        let mut run = Run::default();
        run.connect(&[BUILT_IN, PAD]);
        for _ in 0..4 {
            run.press(Button::Accept);
        }
        run.press_on(BUILT_IN, Button::Left);
        assert_eq!(run.wait(REPEAT), [Effect::Vibrate(PAD.0)]);
        run.connect(&[BUILT_IN, PAD]);
        run.press_on(BUILT_IN, Button::Accept);
        let outcome = &run.test.report.outcomes[VIBRATION];
        assert_eq!(outcome.verdict, Verdict::Passed);
        assert_eq!(outcome.controller.as_deref(), Some(PAD.1));
    }

    #[test]
    fn a_controller_that_goes_while_it_vibrates_does_not_hold_the_tests() {
        let mut run = Run::default();
        run.connect(&[PAD, PAD_AGAIN]);
        for _ in 0..4 {
            run.press(Button::Accept);
        }
        assert_eq!(run.test.scene, Scene::Vibration);
        let effects = run.connect(&[PAD_AGAIN]);
        assert!(effects.contains(&Effect::StartInput(PAD_AGAIN.0)));
        assert_eq!(run.verdicts()[VIBRATION], Verdict::Blocked);
    }

    #[test]
    fn a_second_press_answers_nothing_that_was_not_read() {
        let mut run = Run::default();
        run.press(Button::Accept);
        let (button, controller) = (Button::Accept, Some(PAD.0));
        let effects = run.handle(Input::Pressed { button, controller });
        assert!(effects.is_empty());
        assert_eq!(run.test.scene, Scene::Picture);
    }

    #[test]
    fn a_button_that_answers_as_another_is_asked_again_then_fails() {
        let mut run = Run::at(BOTTOM);
        run.wait(PRESS / 2);
        assert!(run.answer(RIGHT).is_empty());
        assert!(run.test.again);
        assert_eq!(run.test.left(), PRESS - TOGETHER);
        assert_eq!(run.answer(RIGHT)[0], Effect::Judged(BEFORE_CONTROLS));
        assert_eq!(run.outcome(BOTTOM).verdict, Verdict::Failed);
        assert_eq!(run.outcome(BOTTOM).answered, ["right"]);
        assert_eq!(run.test.scene, Scene::Control(1));
        assert!(!run.test.again);
    }

    #[test]
    fn a_slip_before_the_right_button_is_told_and_passes() {
        let mut run = Run::at(BOTTOM);
        run.answer(RIGHT);
        run.answer(BOTTOM);
        assert_eq!(run.outcome(BOTTOM).verdict, Verdict::Passed);
        assert_eq!(run.outcome(BOTTOM).answered, ["right"]);
        run.answer(RIGHT);
        assert!(run.outcome(RIGHT).answered.is_empty());
    }

    #[test]
    fn two_buttons_that_answer_to_one_press_fail_in_either_order() {
        let (bottom, right) = (Place::BottomButton, Place::RightButton);
        for order in [[bottom, right], [right, bottom]] {
            let mut run = Run::at(BOTTOM);
            for again in [false, true] {
                assert_eq!(run.test.again, again);
                run.wait(SETTLE);
                for button in order {
                    run.handle(Input::RawPress(button));
                }
                run.wait(TOGETHER);
            }
            assert_eq!(run.outcome(BOTTOM).verdict, Verdict::Failed);
            assert_eq!(run.outcome(BOTTOM).answered, ["right"]);
        }
    }

    #[test]
    fn a_quick_player_passes() {
        let mut run = Run::at(BOTTOM);
        run.answer(BOTTOM);
        run.now += SETTLE / 2;
        run.handle(Input::RawPress(Place::RightButton));
        run.answer(RIGHT);
        for control in [BOTTOM, RIGHT] {
            assert_eq!(run.outcome(control).verdict, Verdict::Passed);
            assert!(run.outcome(control).answered.is_empty());
        }
    }

    #[test]
    fn a_trigger_answers_once_until_it_is_let_go() {
        let mut run = Run::at(L2);
        for value in [0.91, 0.89, 0.91, 0.89, 0.91] {
            run.wait(SETTLE);
            run.handle(Input::RawAxis(Axis::L2, value));
        }
        assert_eq!(run.outcome(L2).verdict, Verdict::Passed);
        assert!(!run.test.again);
    }

    #[test]
    fn a_trigger_that_is_stuck_fails() {
        let mut run = Run::at(BOTTOM);
        run.handle(Input::RawAxis(Axis::L2, 1.0));
        for _ in 0..=position(L2) {
            run.wait(PRESS);
        }
        assert_eq!(run.outcome(L2).verdict, Verdict::Failed);
        assert_eq!(run.outcome(L2).percent, Some(100));
    }

    #[test]
    fn a_stick_that_turns_the_other_way_is_asked_again_then_fails() {
        let mut run = Run::at(LEFT_STICK);
        for again in [false, true] {
            assert_eq!(run.test.again, again);
            for (x, y) in [(0.0, -1.0), (-1.0, 0.0), (0.0, 1.0), (1.0, 0.0), (0.0, 0.0)] {
                run.handle(Input::RawAxis(Axis::LeftX, 0.0));
                run.handle(Input::RawAxis(Axis::LeftY, y));
                run.handle(Input::RawAxis(Axis::LeftX, x));
            }
        }
        assert_eq!(run.outcome(LEFT_STICK).verdict, Verdict::Failed);
        assert_eq!(
            run.outcome(LEFT_STICK).sides,
            ["up", "left", "down", "right"]
        );
    }

    #[test]
    fn a_trigger_that_stops_short_fails_and_tells_where() {
        let mut run = Run::at(L2);
        assert!(run.pull(Axis::L2, 0.75).is_empty());
        run.wait(PRESS);
        assert_eq!(run.outcome(L2).verdict, Verdict::Failed);
        assert_eq!(run.outcome(L2).percent, Some(75));
    }

    #[test]
    fn a_stick_that_does_not_go_around_fails_and_tells_its_sides() {
        let mut run = Run::at(LEFT_STICK);
        run.handle(Input::RawAxis(Axis::LeftX, 0.0));
        run.handle(Input::RawAxis(Axis::LeftY, 1.0));
        run.wait(PRESS);
        assert_eq!(run.outcome(LEFT_STICK).verdict, Verdict::Failed);
        assert_eq!(run.outcome(LEFT_STICK).sides, ["down"]);
    }

    #[test]
    fn a_stick_that_answers_as_the_other_fails_and_tells_which() {
        let mut run = Run::at(LEFT_STICK);
        assert!(run.turn(Stick::Right).is_empty());
        run.wait(PRESS);
        assert_eq!(run.outcome(LEFT_STICK).verdict, Verdict::Failed);
        assert_eq!(run.outcome(LEFT_STICK).answered, ["right-stick"]);
    }

    #[test]
    fn only_the_home_button_of_the_controller_tested_passes() {
        let mut run = Run::at(HOME);
        run.wait(SETTLE);
        assert!(run.press_on(BUILT_IN, Button::Home).is_empty());
        assert!(run.press(Button::Quick).is_empty());
        assert!(run.test.again);
        run.answer(HOME);
        assert_eq!(run.outcome(HOME).verdict, Verdict::Passed);
        assert_eq!(run.outcome(HOME).answered, ["quick"]);
    }

    #[test]
    fn a_controller_that_answered_once_is_asked_for_everything() {
        let mut run = Run::at(BOTTOM);
        run.answer(BOTTOM);
        for _ in 1..CONTROLS.len() - 1 {
            run.wait(PRESS);
        }
        assert_eq!(run.test.scene, Scene::Control(position(HOME)));
        run.answer(HOME);
        assert_eq!(run.outcome(HOME).verdict, Verdict::Passed);
    }

    #[test]
    fn a_controller_that_goes_is_waited_for_at_the_same_control() {
        // Another one of the same model is there all the time.
        let twin = (7, PAD.1);
        let mut run = Run::at(L2);
        run.connect(&[twin, PAD]);
        assert_eq!(run.connect(&[twin]), [Effect::StopInput]);
        assert_eq!(run.test.scene, Scene::NoController(position(L2)));
        run.wait(CONTROLLER / 2);
        let back = run.connect(&[twin, PAD_AGAIN]);
        assert_eq!(back, [Effect::StartInput(PAD_AGAIN.0)]);
        assert_eq!(run.test.scene, Scene::Control(position(L2)));
        assert_eq!(run.test.left(), PRESS);
    }

    #[test]
    fn a_controller_can_take_the_place_of_the_one_that_went() {
        let mut run = Run::at(BOTTOM);
        run.answer(RIGHT);
        run.connect(&[BUILT_IN]);
        let effects = run.press_on(BUILT_IN, Button::Accept);
        assert_eq!(effects, [Effect::StartInput(BUILT_IN.0)]);
        run.answer(RIGHT);
        assert_eq!(run.test.scene, Scene::Control(0));
        run.answer(BOTTOM);
        assert_eq!(run.outcome(BOTTOM).verdict, Verdict::Passed);
        let tested = run.outcome(BOTTOM).controller.as_deref();
        assert_eq!(tested, Some(BUILT_IN.1));
    }

    #[test]
    fn the_controller_that_the_player_holds_is_the_one_tested() {
        let mut run = Run::at(BOTTOM);
        let effects = run.press_on(BUILT_IN, Button::Accept);
        assert_eq!(effects, [Effect::StartInput(BUILT_IN.0)]);
        run.answer(BOTTOM);
        assert!(run.press_on(PAD, Button::Accept).is_empty());
    }

    #[test]
    fn raw_input_that_ended_is_asked_for_again() {
        let mut run = Run::at(BOTTOM);
        assert_eq!(run.press(Button::Accept), [Effect::StartInput(PAD.0)]);
        assert_eq!(run.test.scene, Scene::Control(0));
    }

    #[test]
    fn a_controller_that_comes_and_goes_does_not_hold_the_console() {
        let mut run = Run::at(BOTTOM);
        while run.test.scene != Scene::End {
            assert!(run.now <= LIMIT);
            run.wait(PRESS / 2);
            run.connect(&[]);
            run.wait(CONTROLLER / 2);
            run.connect(&[PAD]);
        }
        assert!(run.test.report.finished);
    }
}
