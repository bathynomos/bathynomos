//! The contract of stores (`protocols/store.md`) from both sides: what the library asks and
//! accepts, and the program of the store made for the tests, without the unit it runs in.

use std::cell::{Cell, RefCell};
use std::fs;
use std::io::{self, BufRead as _, BufReader, Write as _};
use std::path::Path;
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

use hearth_games::Pace;
use hearth_library::{
    Store, StoreError, StoreNotRun, StoreProgress, StoreQuestion, StoreRunner, StoreWork,
};
use hearth_test_store::{ACCOUNT, ADDRESS, CODE, PLAYER, Server};
use rustix::process::{Pid, Signal, kill_process};
use serde_json::json;
use tempfile::TempDir;

type TestResult = Result<(), Box<dyn std::error::Error>>;

/// Where a unit shows the directory of the request.
const REQUEST: &str = "/run/hearth/request";

/// Runs programs as the service manager does, but for their sandbox.
struct Runner {
    address: String,
    /// In place of the store: a shell script that gets the directory of the request.
    script: Option<String>,
    asked: Mutex<Vec<String>>,
}

impl StoreRunner for Runner {
    fn ask(
        &self,
        question: StoreQuestion<'_>,
        answered: &mut dyn FnMut(&[u8]),
        pace: &dyn Fn() -> Pace,
    ) -> Result<(), StoreNotRun> {
        self.run(question, answered, pace).map_err(|error| {
            println!("{error}");
            StoreNotRun
        })
    }
}

impl Runner {
    fn run(
        &self,
        question: StoreQuestion<'_>,
        answered: &mut dyn FnMut(&[u8]),
        pace: &dyn Fn() -> Pace,
    ) -> io::Result<()> {
        let directory = question.request_dir.display().to_string();
        let text = String::from_utf8_lossy(question.text).replace(REQUEST, &directory);
        let request: serde_json::Value = serde_json::from_str(&text)?;
        if let (Ok(mut asked), Some(name)) = (self.asked.lock(), request["request"].as_str()) {
            asked.push(name.to_owned());
        }
        let mut command = match &self.script {
            Some(script) => {
                let mut command = Command::new("sh");
                command.args(["-c", script, "sh", &directory]);
                command
            }
            None => Command::new(env!("CARGO_BIN_EXE_hearth-test-store")),
        };
        let mut program = command
            .env(ADDRESS, &self.address)
            .env("HEARTH_STORE_STATE", question.state_dir)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()?;
        if let Some(mut input) = program.stdin.take() {
            // A script reads nothing.
            let _ = input.write_all(text.as_bytes());
        }
        let (sender, lines) = mpsc::channel();
        if let Some(output) = program.stdout.take() {
            thread::spawn(move || {
                for line in BufReader::new(output).split(b'\n').map_while(Result::ok) {
                    if sender.send(line).is_err() {
                        break;
                    }
                }
            });
        }
        let id = Pid::from_child(&program);
        loop {
            match pace() {
                Pace::Run => kill_process(id, Signal::CONT)?,
                Pace::Freeze => kill_process(id, Signal::STOP)?,
                Pace::Stop => {
                    program.kill()?;
                    program.wait()?;
                    return Err(io::ErrorKind::Interrupted.into());
                }
            }
            match lines.recv_timeout(Duration::from_millis(5)) {
                Ok(line) => answered(&line),
                Err(mpsc::RecvTimeoutError::Timeout) => {}
                Err(mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        program.wait()?;
        Ok(())
    }
}

/// A console with the store, and the server of that store.
struct Bench {
    dir: TempDir,
    server: Server,
    runner: Runner,
}

const RUN: &dyn Fn() -> Pace = &|| Pace::Run;

impl Bench {
    fn new() -> io::Result<Self> {
        let server = Server::start()?;
        Ok(Self {
            dir: tempfile::tempdir()?,
            runner: Runner {
                address: server.address(),
                script: None,
                asked: Mutex::default(),
            },
            server,
        })
    }

    /// One whose program is a shell script.
    fn with_script(script: &str) -> io::Result<Self> {
        let mut bench = Self::new()?;
        bench.runner.script = Some(script.to_owned());
        Ok(bench)
    }

    fn store(&self) -> io::Result<Store<'_>> {
        let content = self.dir.path().join("content");
        let recipe = content.join("recipe.toml");
        Store::new(
            &self.runner,
            &recipe,
            &content,
            &self.dir.path().join("store"),
        )
    }

    /// The store, once the player has signed in.
    fn signed_in(&self) -> Result<Store<'_>, Box<dyn std::error::Error>> {
        let store = self.store()?;
        store.sign_in(CODE, "en", RUN)?;
        self.asked();
        Ok(store)
    }

    /// The requests since the last call.
    fn asked(&self) -> Vec<String> {
        self.runner
            .asked
            .lock()
            .map(|mut asked| std::mem::take(&mut *asked))
            .unwrap_or_default()
    }

    /// A directory for a request, which stays for the next one of that name.
    fn directory(&self, name: &str) -> io::Result<std::path::PathBuf> {
        let directory = self.dir.path().join(name);
        fs::create_dir_all(&directory)?;
        Ok(directory)
    }

    fn publish(&self, files: &[(&str, &[u8])]) {
        let answer = json!({
            "program": "bin/quest.exe",
            "saves": { "saves": { "in": "user", "path": "Documents/Quest" } },
            "offline_arguments": ["-player={player}"],
            "token": { "item": 7 },
        });
        self.server.publish("quest", "The Quest", files, answer);
    }
}

fn install(
    store: &Store<'_>,
    directory: &Path,
    progress: &mut dyn FnMut(StoreProgress),
    pace: &dyn Fn() -> Pace,
) -> Result<hearth_library::StoreInstall, StoreError> {
    store.install("quest", directory, false, "en", progress, pace)
}

/// Larger than what a socket and a pipe hold.
fn large() -> Vec<u8> {
    (0..8_000_000u32)
        .map(|n| n.to_le_bytes()[n as usize % 3])
        .collect()
}

#[test]
fn a_player_signs_in_sees_the_games_and_signs_out() -> TestResult {
    let bench = Bench::new()?;
    let store = bench.store()?;
    assert_eq!(store.games(&[], "en", RUN), Err(StoreError::SignedOut));
    assert_eq!(store.sign_in("wrong", "en", RUN), Err(StoreError::Refused));
    let account = store.sign_in(CODE, "en", RUN)?;
    assert_eq!(
        (account.id.as_str(), account.name.as_str()),
        (ACCOUNT, PLAYER)
    );

    bench.publish(&[("bin/quest.exe", b"one")]);
    let [quest] = store
        .games(&[], "en", RUN)?
        .try_into()
        .map_err(|_| "one game")?;
    assert_eq!(
        (quest.id.as_str(), quest.title.as_str()),
        ("quest", "The Quest")
    );

    store.sign_out("en", RUN)?;
    assert!(!bench.server.has_session());
    assert_eq!(store.games(&[], "en", RUN), Err(StoreError::SignedOut));
    Ok(())
}

#[test]
fn a_session_that_ended_is_renewed_once() -> TestResult {
    let bench = Bench::new()?;
    let store = bench.signed_in()?;
    bench.server.end_session();
    store.games(&[], "en", RUN)?;
    assert_eq!(bench.asked(), ["list", "renew", "list"]);

    bench.server.forget_session();
    assert_eq!(store.games(&[], "en", RUN), Err(StoreError::SignedOut));
    assert_eq!(bench.asked(), ["list", "renew"]);

    let always = Bench::with_script(r#"echo '{"error": "expired"}'"#)?;
    assert_eq!(
        always.store()?.games(&[], "en", RUN),
        Err(StoreError::SignedOut)
    );

    // It says that renewing works, and never does.
    let script = r#"grep -q renew && echo '{"done": {}}' || echo '{"error": "expired"}'"#;
    let useless = Bench::with_script(script)?;
    assert_eq!(
        useless.store()?.games(&[], "en", RUN),
        Err(StoreError::SignedOut)
    );
    assert_eq!(useless.asked(), ["list", "renew", "list"]);
    let directory = useless.directory("quest")?;
    let installed = install(&useless.store()?, &directory, &mut |_| {}, RUN);
    assert_eq!(installed.err(), Some(StoreError::SignedOut));
    assert_eq!(useless.asked(), ["install", "renew", "install"]);
    Ok(())
}

#[test]
fn a_game_is_installed_then_updated_with_what_changed() -> TestResult {
    let bench = Bench::new()?;
    let store = bench.signed_in()?;
    let directory = bench.directory("quest")?;
    let data = large();
    bench.publish(&[("bin/quest.exe", b"one"), ("data", &data), ("old", b"old")]);
    let mut told = Vec::new();
    let installed = install(&store, &directory, &mut |progress| told.push(progress), RUN)?;
    assert_eq!(
        installed.program.map(|program| program.path).as_deref(),
        Some("bin/quest.exe")
    );
    let size = data.len() as u64 + 6;
    let work = StoreWork {
        download: size,
        written: size,
        installed: size,
    };
    assert_eq!(
        told.first().map(|told| (told.left, told.done)),
        Some((work, 0.0))
    );
    assert_eq!(told.last().map(|told| told.done), Some(1.0));
    let [game] = store
        .games(&["quest"], "en", RUN)?
        .try_into()
        .map_err(|_| "one game")?;
    assert_eq!(game.version, Some(installed.version.clone()));

    bench.server.sent();
    bench.publish(&[("bin/quest.exe", b"two"), ("data", &data)]);
    let updated = install(&store, &directory, &mut |_| {}, RUN)?;
    assert_ne!(updated.version, installed.version);
    assert_eq!(bench.server.sent(), 3);
    let game = Store::game_dir(&directory);
    assert_eq!(fs::read(game.join("bin/quest.exe"))?, b"two");
    assert!(!game.join("old").exists());

    // A file that the player changed is only found by reading them all.
    fs::write(game.join("bin/quest.exe"), "bad")?;
    install(&store, &directory, &mut |_| {}, RUN)?;
    assert_eq!(fs::read(game.join("bin/quest.exe"))?, b"bad");
    store.install("quest", &directory, true, "en", &mut |_| {}, RUN)?;
    assert_eq!(fs::read(game.join("bin/quest.exe"))?, b"two");
    Ok(())
}

#[test]
fn an_installation_goes_on_after_a_lost_connection() -> TestResult {
    let bench = Bench::new()?;
    let store = bench.signed_in()?;
    let directory = bench.directory("quest")?;
    let data = large();
    bench.publish(&[("bin/quest.exe", b"one"), ("data", &data)]);
    bench.server.cut_after(1_000_000);
    let cut = install(&store, &directory, &mut |_| {}, RUN);
    assert_eq!(cut.err(), Some(StoreError::Network));
    assert!(!Store::game_dir(&directory).join("data").exists());

    bench.server.repair();
    let mut told = Vec::new();
    install(&store, &directory, &mut |progress| told.push(progress), RUN)?;
    let left = told.first().map(|told| told.left.download);
    // The program of the test store asks for whole files only of what it lacks.
    assert_eq!(left, Some(data.len() as u64 + 3 - 1_000_000));
    assert_eq!(fs::read(Store::game_dir(&directory).join("data"))?, data);
    Ok(())
}

#[test]
fn a_session_that_ends_during_an_installation_is_renewed_beside_it() -> TestResult {
    let bench = Bench::new()?;
    let store = bench.signed_in()?;
    let directory = bench.directory("quest")?;
    let data = large();
    bench.publish(&[("a", &data), ("b", &data[1..]), ("bin/quest.exe", b"one")]);
    // Ends before anything is done, then again after each of the large files.
    bench.server.end_session();
    let ends = Cell::new(0);
    let mut end_again = |progress: StoreProgress| {
        if progress.done == 0.0 && ends.get() < 2 {
            ends.set(ends.get() + 1);
            bench.server.end_session_after(1);
        }
    };
    install(&store, &directory, &mut end_again, RUN)?;
    let [renewed, installed] = ["renew", "install"];
    assert_eq!(
        bench.asked(),
        [
            installed, renewed, installed, renewed, installed, renewed, installed
        ]
    );
    assert_eq!(fs::read(Store::game_dir(&directory).join("a"))?, data);
    Ok(())
}

#[test]
fn a_file_that_comes_damaged_is_refused() -> TestResult {
    let bench = Bench::new()?;
    let store = bench.signed_in()?;
    let directory = bench.directory("quest")?;
    bench.publish(&[("bin/quest.exe", b"one")]);
    install(&store, &directory, &mut |_| {}, RUN)?;
    bench.publish(&[("bin/quest.exe", b"two")]);
    bench.server.damage("bin/quest.exe");
    let damaged = install(&store, &directory, &mut |_| {}, RUN);
    assert_eq!(damaged.err(), Some(StoreError::Damaged));
    let program = Store::game_dir(&directory).join("bin/quest.exe");
    assert_eq!(fs::read(program)?, b"one");
    Ok(())
}

#[test]
fn an_installation_is_frozen_beside_a_short_request_then_stopped() -> TestResult {
    let bench = Bench::new()?;
    let store = bench.signed_in()?;
    let directory = bench.directory("quest")?;
    let data = large();
    bench.publish(&[("bin/quest.exe", b"one"), ("data", &data)]);
    let has_begun = Cell::new(false);
    let looks = Cell::new(0);
    let games = RefCell::new(None);
    let pace = || {
        if !has_begun.get() {
            return Pace::Run;
        }
        looks.set(looks.get() + 1);
        match looks.get() {
            1..20 => Pace::Freeze,
            20 => {
                *games.borrow_mut() = Some(store.games(&[], "en", RUN));
                Pace::Freeze
            }
            _ => Pace::Stop,
        }
    };
    let stopped = install(&store, &directory, &mut |_| has_begun.set(true), &pace);
    assert_eq!(stopped.err(), Some(StoreError::Stopped));
    let games = games.into_inner().ok_or("no short request")??;
    assert_eq!(games.len(), 1);
    install(&store, &directory, &mut |_| {}, RUN)?;
    Ok(())
}

#[test]
fn an_installation_that_breaks_its_word_is_refused() -> TestResult {
    let left =
        |written: u64| format!(r#"echo '{{"download": 1, "written": {written}, "installed": 1}}'"#);
    let done = r#"echo '{"done": {"version": "1"}}'"#;
    let fill = r#"truncate --size=100M "$1/game/data""#;
    for (script, error) in [
        (
            format!("{}; {fill}; {done}", left(1_000)),
            StoreError::Failed,
        ),
        (format!("{fill}; {done}"), StoreError::Failed),
        (
            format!("{}; sleep 60", left(u64::MAX / 2)),
            StoreError::NoRoom,
        ),
        (format!("{0}; {0}; sleep 60", left(1)), StoreError::Failed),
        ("exit 0".to_owned(), StoreError::Failed),
        (
            r#"echo '{"error": "not-owned"}'"#.to_owned(),
            StoreError::NotOwned,
        ),
    ] {
        let bench = Bench::with_script(&script)?;
        let directory = bench.directory("quest")?;
        let refused = install(&bench.store()?, &directory, &mut |_| {}, RUN);
        assert_eq!(refused.err(), Some(error), "{script}");
    }
    let script = format!("{}; {fill}; {done}", left(100_000_000));
    let bench = Bench::with_script(&script)?;
    let directory = bench.directory("quest")?;
    install(&bench.store()?, &directory, &mut |_| {}, RUN)?;
    Ok(())
}

#[test]
fn an_installation_that_never_gets_further_ends() -> TestResult {
    let script = r#"grep -q '"renew"' && echo '{"done": {}}' && exit
        echo '{"download": 9, "written": 9, "installed": 9}'
        echo '{"progress": 0.5}'
        echo '{"error": "expired"}'"#;
    let bench = Bench::with_script(script)?;
    let directory = bench.directory("quest")?;
    let installed = install(&bench.store()?, &directory, &mut |_| {}, RUN);
    assert_eq!(installed.err(), Some(StoreError::SignedOut));
    assert_eq!(
        bench.asked(),
        ["install", "renew", "install", "renew", "install"]
    );

    // The store publishes a larger version near the end of the first.
    let script = r#"grep -q '"renew"' && echo '{"done": {}}' && exit
        run=$(cat "$1/run" 2> /dev/null || echo 0); echo $((run + 1)) > "$1/run"
        set -- 1000 40000 30000 20000 0; shift $run
        echo "{\"download\": $1, \"written\": 0, \"installed\": 0}"
        [ $1 = 0 ] && echo '{"done": {"version": "2"}}' || echo '{"error": "expired"}'"#;
    let bench = Bench::with_script(script)?;
    let directory = bench.directory("quest")?;
    install(&bench.store()?, &directory, &mut |_| {}, RUN)?;
    Ok(())
}

#[test]
fn what_a_program_writes_leads_nowhere_else() -> TestResult {
    let outside = tempfile::tempdir()?;
    fs::write(outside.path().join("quest.exe"), "")?;
    let outside = outside.path().display();

    let game = format!(
        r#"rmdir "$1/game"; ln -s {outside} "$1/game"
        echo '{{"done": {{"version": "1", "program": "quest.exe"}}}}'"#
    );
    let bench = Bench::with_script(&game)?;
    let directory = bench.directory("quest")?;
    for _ in 0..2 {
        let installed = install(&bench.store()?, &directory, &mut |_| {}, RUN);
        assert_eq!(installed.err(), Some(StoreError::Failed));
    }

    let done =
        r#"echo '{"done": {"version": "1", "token": {}, "save": "a", "arguments": ["{proof}"]}}'"#;
    for (script, is_kept) in [
        ("echo 7 > \"$1/proof\"".to_owned(), true),
        ("true".to_owned(), false),
        (format!("ln -s {outside}/quest.exe \"$1/proof\""), false),
        ("mkdir \"$1/proof\"".to_owned(), false),
        ("truncate --size=2M \"$1/proof\"".to_owned(), false),
    ] {
        let bench = Bench::with_script(&format!("{script}; {done}"))?;
        let store = bench.store()?;
        let installed = install(&store, &bench.directory("quest")?, &mut |_| {}, RUN)?;
        let token = installed.token.ok_or("no token")?;
        let arguments = store.token(&token, &bench.directory("start")?, "en", RUN);
        assert_eq!(arguments.is_ok(), is_kept, "{script}");
    }

    let save = format!(r#"mkdir "$1/saves"; ln -s {outside} "$1/saves/more"; {done}"#);
    let bench = Bench::with_script(&save)?;
    let fetched = bench
        .store()?
        .fetch_save("quest", "a", &bench.directory("save")?, "en", RUN);
    assert_eq!(fetched, Err(StoreError::Failed));
    Ok(())
}

#[test]
fn a_save_is_fetched_again_in_an_empty_directory() -> TestResult {
    let script = r#"grep -q '"renew"' && touch "$HEARTH_STORE_STATE/new" && echo '{"done": {}}' && exit
        mkdir "$1/saves" || exit
        [ -e "$HEARTH_STORE_STATE/new" ] && echo '{"done": {"save": "a"}}' || echo '{"error": "expired"}'"#;
    let bench = Bench::with_script(script)?;
    let directory = bench.directory("save")?;
    bench
        .store()?
        .fetch_save("quest", "a", &directory, "en", RUN)?;
    assert_eq!(bench.asked(), ["fetch-save", "renew", "fetch-save"]);
    Ok(())
}

#[test]
fn a_request_that_waits_for_its_turn_can_be_stopped() -> TestResult {
    let bench = Bench::with_script("exec sleep 60")?;
    let store = bench.store()?;
    let second = Cell::new(None);
    let pace = || {
        second.set(
            second
                .get()
                .or_else(|| Some(store.games(&[], "en", &|| Pace::Stop).err())),
        );
        Pace::Stop
    };
    assert_eq!(store.games(&[], "en", &pace), Err(StoreError::Stopped));
    assert_eq!(second.get(), Some(Some(StoreError::Stopped)));
    assert_eq!(bench.asked(), ["list"]);
    Ok(())
}

#[test]
fn a_start_with_the_network_has_a_token_and_a_proof() -> TestResult {
    let bench = Bench::new()?;
    let store = bench.signed_in()?;
    bench.publish(&[("bin/quest.exe", b"one")]);
    let installed = install(&store, &bench.directory("quest")?, &mut |_| {}, RUN)?;
    let token = installed.token.ok_or("no token")?;
    let start = bench.directory("start")?;
    let arguments = store.token(&token, &start, "en", RUN)?;
    let filled: Vec<_> = arguments
        .iter()
        .map(|argument| argument.fill("Ana", "en", r"Z:\proof"))
        .collect();
    assert_eq!(filled, ["-token=access-1", r"-proof=Z:\proof"]);
    assert_eq!(fs::read_to_string(start.join("proof"))?, "7");
    Ok(())
}

#[test]
fn a_save_goes_to_the_store_and_comes_back() -> TestResult {
    let bench = Bench::new()?;
    let store = bench.signed_in()?;
    assert_eq!(store.save_state("quest", "en", RUN)?, None);
    let empty = bench.directory("empty")?;
    assert_eq!(store.send_save("quest", &empty, "en", RUN)?, None);

    let mine = bench.directory("mine")?;
    fs::create_dir(mine.join("saves"))?;
    fs::write(mine.join("saves/slot1"), "level 3")?;
    let sent = store
        .send_save("quest", &mine, "en", RUN)?
        .ok_or("nothing sent")?;
    assert_eq!(store.save_state("quest", "en", RUN)?, Some(sent.clone()));

    let other = bench.directory("other")?;
    store.fetch_save("quest", &sent, &other, "en", RUN)?;
    assert_eq!(fs::read_to_string(other.join("saves/slot1"))?, "level 3");

    fs::write(mine.join("saves/slot1"), "level 4")?;
    store.send_save("quest", &mine, "en", RUN)?;
    let late = bench.directory("late")?;
    let changed = store.fetch_save("quest", &sent, &late, "en", RUN);
    assert_eq!(changed, Err(StoreError::Changed));
    Ok(())
}
