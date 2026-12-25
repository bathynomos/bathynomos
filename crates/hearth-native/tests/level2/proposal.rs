//! The saves that an app proposes. The program writes the files, and the test
//! speaks for it on its socket and plays the shell.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use anyhow::ensure;
use hearth_test_unit::Unit;

use crate::harness::Console;
use crate::link::App;
use crate::{TestResult, play_forever};

const RED: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
const BLUE: &str = "cb8379ac2098aa165029e3938a51da0bcecfc008fd6795f401178647f96c5b34";
const NOT_GIVEN: &str = "0000000000000000000000000000000000000000000000000000000000000000";

/// An app that was given two games, and runs what is written in `~/task`.
struct Editor {
    console: Console,
    unit: Unit,
}

impl Editor {
    fn open() -> anyhow::Result<Editor> {
        let mut console = Console::new()?;
        let recipe = include_str!("recipe.toml")
            .replace("type = \"game\"", "type = \"app\"")
            .replace(
                "[environment]",
                "[game_saves]\nsystems = [\"gb\"]\n\n[environment]\nGAMES = \"{games}\"",
            );
        console.write("game/recipe.toml", &recipe)?;
        console.write(&format!("lent/{RED}/save"), "red.")?;
        console.write(&format!("lent/{BLUE}/save"), "blue")?;
        let script = r#"
            cd /run/hearth/proposed
            echo > ~/started
            while :; do
                if [ -e ~/task ]; then . ~/task; rm ~/task; fi
                sleep 0.02
            done
        "#;
        let unit = play_forever(&mut console, script)?;
        Ok(Editor { console, unit })
    }

    /// Has the program run `task`, in the directory of what it proposes.
    fn run(&self, task: &str) -> TestResult {
        // A layer does not show what is added below the mount.
        let home = self.inside("home")?;
        fs::write(home.join("next"), task)?;
        fs::rename(home.join("next"), home.join("task"))?;
        eventually(|| Ok(!home.join("task").exists()))
    }

    /// The directory `name` of `/run/hearth`, as the program sees it.
    fn inside(&self, name: &str) -> anyhow::Result<PathBuf> {
        Ok(format!("/proc/{}/root/run/hearth/{name}", self.unit.first()?).into())
    }

    /// Connects, past what every connection is told.
    fn connect(&self) -> anyhow::Result<App> {
        let mut app = App::connect(&self.unit)?;
        app.hear()?;
        app.hear()?;
        Ok(app)
    }

    /// Waits until the proposal `number` is announced.
    fn announced(&self, number: u64) -> TestResult {
        let control = self.unit.control()?;
        eventually(|| Ok(zbus::block_on(control.proposal())? == number))
    }
}

fn eventually(holds: impl Fn() -> anyhow::Result<bool>) -> TestResult {
    let started = Instant::now();
    while !holds()? {
        ensure!(started.elapsed() < Duration::from_secs(10), "it never does");
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

#[test]
fn saves_are_handed_over_until_their_answer() -> TestResult {
    let editor = Editor::open()?;
    let control = editor.unit.control()?;
    assert_eq!(zbus::block_on(control.take_proposal())?, (0, Vec::new()));
    let mut app = editor.connect()?;
    let exchange = format!("printf RED. > {RED}; printf BLUE > {BLUE}");
    editor.run(&exchange)?;
    app.say("propose-saves")?;
    editor.announced(1)?;
    // The copy was taken: what the app changes now is not in it.
    editor.run(&format!("printf late > {RED}"))?;
    for _ in 0..2 {
        let (number, mut saves) = zbus::block_on(control.take_proposal())?;
        saves.sort();
        assert_eq!(number, 1);
        assert_eq!(
            saves,
            [
                (RED.to_owned(), b"RED.".to_vec()),
                (BLUE.to_owned(), b"BLUE".to_vec())
            ]
        );
    }

    // It answers another one.
    zbus::block_on(control.answer_proposal(2, "failed"))?;
    assert_eq!(zbus::block_on(control.proposal())?, 1);
    zbus::block_on(control.answer_proposal(1, ""))?;
    assert_eq!(zbus::block_on(control.proposal())?, 0);
    assert_eq!(app.hear()?, "saves-kept");
    assert_eq!(fs::read_dir(editor.inside("proposed")?)?.count(), 0);

    editor.run(&exchange)?;
    app.say("propose-saves")?;
    editor.announced(2)?;
    zbus::block_on(control.answer_proposal(2, "no-space"))?;
    assert_eq!(app.hear()?, "saves-refused no-space");

    // Nothing to keep.
    app.say("propose-saves")?;
    assert_eq!(app.hear()?, "saves-kept");
    assert_eq!(zbus::block_on(control.proposal())?, 0);
    Ok(())
}

#[test]
fn what_an_app_may_not_propose_never_reaches_the_shell() -> TestResult {
    let editor = Editor::open()?;
    let mut app = editor.connect()?;
    for (task, refusal) in [
        (format!("printf longer > {RED}"), "size"),
        (format!("printf save > {NOT_GIVEN}"), "access"),
        ("printf save > notes".to_owned(), "access"),
        (format!("ln -s $GAMES/{RED}/save {RED}"), "failed"),
        (format!("mkfifo {RED}"), "failed"),
    ] {
        editor.run(&task)?;
        app.say("propose-saves")?;
        assert_eq!(app.hear()?, format!("saves-refused {refusal}"), "{task}");
        assert_eq!(
            fs::read_dir(editor.inside("proposed")?)?.count(),
            0,
            "{task}"
        );
    }
    // The game is taken back.
    fs::remove_file(editor.console.path(format!("lent/{BLUE}/save")))?;
    editor.run(&format!("printf BLUE > {BLUE}"))?;
    app.say("propose-saves")?;
    assert_eq!(app.hear()?, "saves-refused access");
    // Another directory in place of the one that is read.
    editor.run(&format!(
        "cd /; rmdir $OLDPWD; mkdir $OLDPWD; printf RED. > $OLDPWD/{RED}"
    ))?;
    app.say("propose-saves")?;
    assert_eq!(app.hear()?, "saves-refused failed");
    assert_eq!(
        zbus::block_on(editor.unit.control()?.take_proposal())?,
        (0, Vec::new())
    );
    Ok(())
}

#[test]
fn a_proposal_has_a_limit_in_all() -> TestResult {
    const LIMIT: usize = 32 * 1024 * 1024;
    let editor = Editor::open()?;
    for game in [RED, BLUE] {
        let given = editor.console.path(format!("lent/{game}/save"));
        fs::File::create(given)?.set_len(LIMIT as u64)?;
    }
    let mut app = editor.connect()?;
    for (task, is_kept) in [
        (format!("truncate -s 32M {RED}; printf b > {BLUE}"), false),
        (format!("truncate -s 32M {RED}"), true),
        (format!("truncate -s 16M {RED} {BLUE}"), true),
    ] {
        editor.run(&task)?;
        app.say("propose-saves")?;
        if is_kept {
            let control = editor.unit.control()?;
            eventually(|| Ok(zbus::block_on(control.proposal())? != 0))?;
            let (number, saves) = zbus::block_on(control.take_proposal())?;
            let size: usize = saves.iter().map(|(_, save)| save.len()).sum();
            assert_eq!(size, LIMIT, "{task}");
            zbus::block_on(control.answer_proposal(number, ""))?;
            assert_eq!(app.hear()?, "saves-kept", "{task}");
        } else {
            assert_eq!(app.hear()?, "saves-refused size", "{task}");
        }
    }
    Ok(())
}

#[test]
fn a_proposal_outlives_the_connection_that_made_it() -> TestResult {
    let editor = Editor::open()?;
    let control = editor.unit.control()?;
    let write = format!("printf RED. > {RED}");
    editor.run(&write)?;
    let mut app = editor.connect()?;
    app.say("propose-saves")?;
    editor.announced(1)?;
    // A second one before the answer closes the connection.
    app.say("propose-saves")?;
    assert_eq!(app.hear()?, "");
    let mut again = editor.connect()?;
    again.say("propose-saves")?;
    assert_eq!(again.hear()?, "");

    let mut last = editor.connect()?;
    assert_eq!(zbus::block_on(control.take_proposal())?.0, 1);
    zbus::block_on(control.answer_proposal(1, "changed"))?;
    editor.run(&write)?;
    last.say("propose-saves")?;
    editor.announced(2)?;
    zbus::block_on(control.answer_proposal(2, ""))?;
    // Nothing of the first.
    assert_eq!(last.hear()?, "saves-kept");
    Ok(())
}
