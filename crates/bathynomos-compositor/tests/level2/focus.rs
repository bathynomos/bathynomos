//! Keyboard focus, observed through `wl_keyboard.enter` and `leave`.

use anyhow::ensure;
use wayland_client::Proxy;

use crate::client::{Client, KeyboardEvent, WindowSpec};
use crate::harness::Compositor;
use crate::scenario::{
    GAME_A, GAME_B, connect_game, foreground_game, return_home, show_home, show_overlay,
    start_shell,
};

const OUTPUT: &str = "HDMI-A-1";
/// The code of the key A in Linux.
const KEY_A: u32 = 30;

#[test]
fn keyboard_focus_follows_home_the_game_and_the_overlay() -> anyhow::Result<()> {
    let compositor = Compositor::start(&[&format!("{OUTPUT}:1920x1080")])?;
    compositor.wait_first_frame(OUTPUT)?;
    let mut shell = start_shell(&compositor)?;
    shell.bind_keyboard()?;
    let home = show_home(&mut shell)?;
    shell.wait_keyboard_focus(&home, "home to get the keyboard", true)?;

    let untrusted = shell.create_game_socket(Some("org.example"), Some("foreign"))?;
    let mut stranger = Client::connect_to(untrusted.path())?;
    stranger.bind_keyboard()?;
    stranger.show(WindowSpec::opaque(GAME_A))?;

    let mut game = connect_game(&mut shell, "game-a")?;
    game.client.bind_keyboard()?;
    let window = game.client.show(WindowSpec::opaque(GAME_A))?;
    game.client.roundtrip()?;
    ensure!(
        !game.client.has_keyboard_focus(&window),
        "a game behind home has the keyboard"
    );

    foreground_game(&mut shell, "game-a")?;
    game.client
        .wait_keyboard_focus(&window, "the keyboard to arrive on window", true)?;
    shell.wait_keyboard_focus(&home, "the keyboard to leave home", false)?;

    let overlay = show_overlay(&mut shell)?;
    shell.wait_keyboard_focus(&overlay, "the keyboard to arrive on overlay", true)?;
    shell.unmap(&overlay)?;
    shell.wait_keyboard_focus(&overlay, "the keyboard to leave overlay", false)?;

    return_home(&mut shell, "game-a")?;
    shell.wait_keyboard_focus(&home, "the keyboard to arrive on home", true)?;

    stranger.roundtrip()?;
    ensure!(
        stranger.state.keyboard_events.is_empty(),
        "an untrusted client received {:?}",
        stranger.state.keyboard_events
    );
    Ok(())
}

#[test]
fn a_game_is_not_told_that_the_shell_has_the_keyboard() -> anyhow::Result<()> {
    let compositor = Compositor::start(&[&format!("{OUTPUT}:1920x1080")])?;
    compositor.wait_first_frame(OUTPUT)?;
    let mut shell = start_shell(&compositor)?;
    shell.bind_keyboard()?;
    let home = show_home(&mut shell)?;
    let mut game = connect_game(&mut shell, "game-a")?;
    game.client.bind_keyboard()?;
    let window = game.client.show(WindowSpec::opaque(GAME_A))?;
    foreground_game(&mut shell, "game-a")?;
    game.client
        .wait_keyboard_focus(&window, "the keyboard to arrive on window", true)?;
    game.client.state.keyboard_events.clear();

    let a_key = |pressed| KeyboardEvent::Key {
        key: KEY_A,
        pressed,
    };
    let press = |pressed| {
        let state = if pressed { "down" } else { "up" };
        compositor.control_ok(&format!("key {KEY_A} {state}"))
    };
    let mut ensure_told = |expected: &[KeyboardEvent], when: &str| {
        game.client.roundtrip()?;
        let events = std::mem::take(&mut game.client.state.keyboard_events);
        ensure!(events == expected, "{when}, the game received {events:?}");
        Ok(())
    };

    press(true)?;
    ensure_told(&[a_key(true)], "with a key pressed")?;
    let overlay = show_overlay(&mut shell)?;
    shell.wait_keyboard_focus(&overlay, "the keyboard to arrive on overlay", true)?;
    ensure_told(&[a_key(false)], "under the overlay")?;
    press(false)?;
    press(true)?;
    ensure_told(&[], "while the shell is typed on")?;
    shell.unmap(&overlay)?;
    shell.wait_keyboard_focus(&overlay, "the keyboard to leave overlay", false)?;
    press(false)?;
    ensure_told(&[], "back from the overlay")?;

    return_home(&mut shell, "game-a")?;
    shell.wait_keyboard_focus(&home, "the keyboard to arrive on home", true)?;
    foreground_game(&mut shell, "game-a")?;
    shell.wait_keyboard_focus(&home, "the keyboard to leave home", false)?;
    ensure_told(&[], "back from home")?;
    press(true)?;
    press(false)?;
    ensure_told(&[a_key(true), a_key(false)], "typed on again")
}

#[test]
fn a_game_behind_home_loses_the_keyboard_to_the_next_program() -> anyhow::Result<()> {
    let compositor = Compositor::start(&[&format!("{OUTPUT}:1920x1080")])?;
    compositor.wait_first_frame(OUTPUT)?;
    let mut shell = start_shell(&compositor)?;
    show_home(&mut shell)?;
    let mut first = connect_game(&mut shell, "game-a")?;
    let mut second = connect_game(&mut shell, "game-b")?;
    first.client.bind_keyboard()?;
    second.client.bind_keyboard()?;
    let first_window = first.client.show(WindowSpec::opaque(GAME_A))?;
    let second_window = second.client.show(WindowSpec::opaque(GAME_B))?;

    foreground_game(&mut shell, "game-a")?;
    first
        .client
        .wait_keyboard_focus(&first_window, "the first game to get the keyboard", true)?;
    return_home(&mut shell, "game-a")?;
    foreground_game(&mut shell, "game-b")?;
    second.client.wait_keyboard_focus(
        &second_window,
        "the second game to get the keyboard",
        true,
    )?;
    first
        .client
        .wait_keyboard_focus(&first_window, "the first game to lose it", false)?;
    first
        .client
        .wait_toplevel(&first_window, "the first game to be inactive", |t| {
            !t.is_activated()
        })
}

#[test]
fn a_keyboard_bound_late_knows_what_the_others_do() -> anyhow::Result<()> {
    let compositor = Compositor::start(&[&format!("{OUTPUT}:1920x1080")])?;
    compositor.wait_first_frame(OUTPUT)?;
    let mut shell = start_shell(&compositor)?;
    let home = show_home(&mut shell)?;
    shell.bind_keyboard()?;
    let mut game = connect_game(&mut shell, "game-a")?;
    let window = game.client.show(WindowSpec::opaque(GAME_A))?;
    foreground_game(&mut shell, "game-a")?;
    shell.wait_keyboard_focus(&home, "the keyboard to leave home", false)?;

    // Pressed before the game has a keyboard, which hears of it as it comes.
    compositor.control_ok(&format!("key {KEY_A} down"))?;
    game.client.bind_keyboard()?;
    game.client
        .wait_keyboard_focus(&window, "the first keyboard to have the focus", true)?;
    compositor.control_ok(&format!("key {KEY_A} up"))?;
    game.client.roundtrip()?;
    let released = KeyboardEvent::Key {
        key: KEY_A,
        pressed: false,
    };
    ensure!(
        game.client.state.keyboard_events.last() == Some(&released),
        "the key stays pressed for the game"
    );

    return_home(&mut shell, "game-a")?;
    shell.wait_keyboard_focus(&home, "the keyboard to arrive on home", true)?;
    game.client.state.keyboard_events.clear();
    game.client.bind_keyboard()?;
    ensure!(
        game.client.state.keyboard_events.is_empty(),
        "a keyboard has the focus behind home"
    );
    foreground_game(&mut shell, "game-a")?;
    shell.wait_keyboard_focus(&home, "the keyboard to leave home", false)?;
    game.client.roundtrip()?;
    let events = &game.client.state.keyboard_events;
    ensure!(
        *events == [KeyboardEvent::Enter(window.surface.id())],
        "the game received {events:?} for its second keyboard"
    );
    Ok(())
}
