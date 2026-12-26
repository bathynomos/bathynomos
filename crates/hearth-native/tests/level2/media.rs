//! An app that goes on behind another program: what it says it plays, and what it is told.

use std::fs;
use std::io::Read as _;
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use anyhow::Context as _;
use evdev::uinput::VirtualDevice;
use evdev::{AttributeSet, EventType, InputEvent, KeyCode};
use futures_util::StreamExt as _;
use hearth_test_unit::{Unit, wait_for};
use zbus::MessageStream;

use crate::harness::Console;
use crate::link::App;
use crate::{TestResult, play_forever};

const TIMEOUT: Duration = Duration::from_secs(5);

/// Starts the app `script`, which can go on behind another program.
fn open_player(console: &mut Console, script: &str) -> anyhow::Result<Unit> {
    let recipe = include_str!("recipe.toml")
        .replace("format = 1", "format = 2")
        .replace("type = \"game\"", "type = \"app\"\nbackground = true");
    console.write("game/recipe.toml", &recipe)?;
    play_forever(console, script)
}

/// Connects as the app, which takes orders.
fn connect(unit: &Unit) -> anyhow::Result<App> {
    let mut app = App::connect(unit)?;
    assert_eq!(app.hear()?, "button_labels xbox");
    assert_eq!(app.hear()?, "confirm_button bottom");
    app.say("media-control")?;
    Ok(app)
}

/// Waits until `holds` of what the shell sees.
fn wait_until(holds: impl AsyncFn() -> zbus::Result<bool>) -> TestResult {
    let asked = Instant::now();
    while !zbus::block_on(holds())? {
        anyhow::ensure!(asked.elapsed() < TIMEOUT, "the app is not heard");
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

/// The name of the error in `answer`, below those of the interface.
fn refusal<T: std::fmt::Debug>(answer: zbus::Result<T>) -> String {
    match answer {
        Err(zbus::Error::MethodError(name, _, _)) => name
            .trim_start_matches("org.hearth.Media1.Error.")
            .to_owned(),
        answer => format!("{answer:?}"),
    }
}

#[test]
fn the_shell_reads_what_an_app_plays_and_passes_orders_on() -> TestResult {
    let mut console = Console::new()?;
    let unit = open_player(&mut console, &forever(""))?;
    let media = unit.media()?;
    assert!(!zbus::block_on(media.controllable())?);
    assert_eq!(zbus::block_on(media.state())?, "stopped");
    assert_eq!(refusal(zbus::block_on(media.play())), "NotControllable");
    assert_eq!(
        refusal(zbus::block_on(media.set_in_front(false))),
        "NotControllable"
    );

    let mut app = connect(&unit)?;
    app.say("media-title A\u{202e} \tsong\nmedia-artist Someone\nmedia-state playing")?;
    wait_until(async || Ok(media.state().await? == "playing"))?;
    assert!(zbus::block_on(media.controllable())?);
    assert_eq!(zbus::block_on(media.title())?, "A song");
    assert_eq!(zbus::block_on(media.artist())?, "Someone");

    zbus::block_on(async {
        media.play().await?;
        media.pause().await?;
        media.next().await?;
        media.previous().await
    })?;
    for order in ["play", "pause", "next", "previous"] {
        assert_eq!(app.hear()?, format!("media {order}"));
    }

    // What it said goes with its connection.
    drop(app);
    wait_until(async || Ok(!media.controllable().await?))?;
    assert_eq!(zbus::block_on(media.state())?, "stopped");
    assert_eq!(zbus::block_on(media.title())?, "");
    Ok(())
}

#[test]
fn an_app_that_does_not_stop_talking_is_heard_at_a_pace() -> TestResult {
    const LAST: &str = "The last song";
    let mut console = Console::new()?;
    let unit = open_player(&mut console, &forever(""))?;
    let media = unit.media()?;
    let mut app = connect(&unit)?;
    wait_until(async || media.controllable().await)?;

    let mut signals = MessageStream::from(media.inner().connection());
    let (heard, titles) = mpsc::channel();
    thread::spawn(move || {
        while let Some(Ok(signal)) = zbus::block_on(signals.next()) {
            let mut texts = signal.data().windows(LAST.len());
            // The test may have ended.
            let _ = heard.send(texts.any(|text| text == LAST.as_bytes()));
        }
    });
    let asked = Instant::now();
    let mut songs = 0;
    while asked.elapsed() < Duration::from_secs(1) {
        app.say(&format!(
            "media-title {songs}\nmedia-cover /run/hearth/{songs}"
        ))?;
        songs += 1;
    }
    app.say(&format!("media-title {LAST}"))?;

    let mut told = 1;
    while !titles.recv_timeout(TIMEOUT)? {
        told += 1;
    }
    let most = asked.elapsed().as_millis() / 100 + 2;
    assert!(told <= most, "{songs} songs were told {told} times");
    assert!(songs > 100 * told, "{songs} songs");
    assert_eq!(zbus::block_on(media.title())?, LAST);
    Ok(())
}

#[test]
fn a_state_no_app_has_closes_its_connection() -> TestResult {
    let mut console = Console::new()?;
    let unit = open_player(&mut console, &forever(""))?;
    for line in ["media-state loud", "media-control"] {
        let mut app = connect(&unit)?;
        app.say(line)?;
        assert_eq!(app.hear()?, "", "after {line}");
    }
    let mut app = App::connect(&unit)?;
    app.hear()?;
    app.hear()?;
    app.say("media-title Early")?;
    assert_eq!(app.hear()?, "");
    Ok(())
}

#[test]
fn a_cover_is_a_file_of_the_app_and_nothing_else() -> TestResult {
    let mut console = Console::new()?;
    console.write("secret", "secret")?;
    let secret = console.path("secret").display().to_string();
    let unit = open_player(
        &mut console,
        &forever(&format!(
            r#"
            echo picture > ~/cover
            ln -s cover ~/near
            ln -s {secret} ~/away
            ln -s ../../../{secret} ~/above
            ln -s /proc/self/fd ~/engine
            mkfifo ~/pipe
        "#
        )),
    )?;
    let media = unit.media()?;
    let mut app = connect(&unit)?;
    assert_eq!(refusal(zbus::block_on(media.open_cover())), "NoCover");

    let mut revision = 0;
    let mut open = |path: &str| -> anyhow::Result<zbus::Result<zbus::OwnedFd>> {
        app.say(&format!("media-cover {path}"))?;
        let before = revision;
        wait_until(async || Ok(media.cover_revision().await? != before))?;
        revision = zbus::block_on(media.cover_revision())?;
        Ok(zbus::block_on(media.open_cover()))
    };
    for path in ["cover", "near"] {
        let cover = open(&format!("/run/hearth/home/{path}"))??;
        let mut content = String::new();
        fs::File::from(std::os::fd::OwnedFd::from(cover)).read_to_string(&mut content)?;
        assert_eq!(content, "picture\n", "{path}");
    }
    for path in [
        "/run/hearth/home/away",
        "/run/hearth/home/above",
        "/run/hearth/home/engine/0",
        "/run/hearth/home/pipe",
        "/run/hearth/home",
        "/run/hearth/home/missing",
        "/run/hearth/../../etc/passwd",
        "/etc/passwd",
        "cover",
    ] {
        assert_eq!(refusal(open(path)?), "NoCover", "{path}");
    }
    assert_eq!(refusal(open("")?), "NoCover");
    assert_eq!(revision, 0);
    Ok(())
}

#[test]
fn an_app_behind_another_program_sees_no_controller() -> TestResult {
    let mut console = Console::new()?;
    console.write("devices/event7", "")?;
    // It writes each change of what it sees.
    let unit = open_player(
        &mut console,
        r#"
        echo > ~/started
        while :; do
            now=$(ls /dev/input)
            [ "$now" = "$before" ] || echo "${now:-none}" >> ~/seen
            before=$now
            sleep 0.02
        done
    "#,
    )?;
    let seen = console.path("saves/ann/home/seen");
    let sees = |expected: &str| {
        wait_until(async || Ok(fs::read_to_string(&seen).is_ok_and(|seen| seen == expected)))
            .with_context(|| format!("it does not see {expected:?}"))
    };
    let media = unit.media()?;
    let mut app = connect(&unit)?;
    wait_until(async || media.controllable().await)?;
    assert!(zbus::block_on(media.in_front())?);
    sees("event7\n")?;

    for _ in 0..2 {
        zbus::block_on(media.set_in_front(false))?;
    }
    assert!(!zbus::block_on(media.in_front())?);
    assert_eq!(app.hear()?, "background");
    sees("event7\nnone\n")?;

    // A new connection of the app is told where it is.
    let mut app = connect(&unit)?;
    assert_eq!(app.hear()?, "background");

    for _ in 0..2 {
        zbus::block_on(media.set_in_front(true))?;
    }
    assert!(zbus::block_on(media.in_front())?);
    assert_eq!(app.hear()?, "foreground");
    sees("event7\nnone\nevent7\n")?;

    // Each was told once.
    zbus::block_on(media.play())?;
    assert_eq!(app.hear()?, "media play");
    Ok(())
}

/// A program that reads a virtual gamepad, whose device is `$device`.
fn with_gamepad(
    test: impl FnOnce(&mut Console, &mut VirtualDevice, &str) -> TestResult,
) -> TestResult {
    let mut gamepad = VirtualDevice::builder()?
        .name("Test gamepad")
        .with_keys(&AttributeSet::from_iter([KeyCode::BTN_SOUTH]))?
        .build()?;
    let device = gamepad
        .enumerate_dev_nodes_blocking()?
        .next()
        .context("the gamepad has no device")??;
    // Once udev has given access to it.
    wait_until(async || Ok(fs::File::open(&device).is_ok()))?;
    let mut console = Console::new()?;
    console.devices = "/dev/input".into();
    let device = device.display().to_string();
    test(&mut console, &mut gamepad, &device)
}

#[test]
#[ignore = "needs /dev/uinput"]
fn an_app_that_lets_go_of_its_controller_goes_behind_and_gets_it_back() -> TestResult {
    with_gamepad(|console, gamepad, device| {
        let script = format!(
            r#"
            exec 3< {device}
            echo > ~/started
            while [ -e {device} ]; do sleep 0.02; done
            sleep 0.3
            exec 3<&-
            while [ ! -e {device} ]; do sleep 0.02; done
            exec 3< {device}
            echo > ~/again
            head -c 24 <&3 > ~/press
            echo > ~/pressed
            while :; do sleep 0.02; done
        "#
        );
        let unit = open_player(console, &script)?;
        let media = unit.media()?;
        let mut app = connect(&unit)?;
        wait_until(async || media.controllable().await)?;
        let asked = Instant::now();
        zbus::block_on(media.set_in_front(false))?;
        let waited = asked.elapsed().as_secs_f32();
        assert!((0.3..0.9).contains(&waited), "{waited} s");
        assert_eq!(app.hear()?, "background");
        assert!(!console.path("saves/ann/home/again").exists());

        zbus::block_on(media.set_in_front(true))?;
        wait_for(&console.path("saves/ann/home/again"))?;
        gamepad.emit(&[InputEvent::new(EventType::KEY.0, KeyCode::BTN_SOUTH.0, 1)])?;
        wait_for(&console.path("saves/ann/home/pressed"))?;
        Ok(())
    })
}

#[test]
#[ignore = "needs /dev/uinput"]
fn an_app_that_keeps_a_controller_does_not_go_behind() -> TestResult {
    with_gamepad(|console, _, device| {
        // By a process that has left its parent.
        stays_in_front(console, &forever(&format!("(sleep 60 3< {device} &)")))
    })
}

#[test]
fn an_app_that_cannot_be_looked_into_does_not_go_behind() -> TestResult {
    let hidden = "cp /usr/bin/sleep ~/hold; chmod 0111 ~/hold; ~/hold 60 &";
    stays_in_front(&mut Console::new()?, &forever(hidden))
}

/// Has the app `script` fail to go behind.
fn stays_in_front(console: &mut Console, script: &str) -> TestResult {
    let unit = open_player(console, script)?;
    let media = unit.media()?;
    let mut app = connect(&unit)?;
    wait_until(async || media.controllable().await)?;
    let asked = Instant::now();
    let kept = zbus::block_on(media.set_in_front(false));
    assert_eq!(refusal(kept), "HoldsControllers");
    let waited = asked.elapsed().as_secs_f32();
    assert!((1.0..1.9).contains(&waited), "{waited} s");
    assert!(zbus::block_on(media.in_front())?);
    assert_eq!(app.hear()?, "background");
    assert_eq!(app.hear()?, "foreground");
    Ok(())
}

/// A script that does `first`, then runs until it is told to end.
fn forever(first: &str) -> String {
    format!("{first}\necho > ~/started\nwhile :; do sleep 0.02; done")
}
