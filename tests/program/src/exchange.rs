//! An app that works with the saves of the games it is given (`protocols/recipe.md`): it moves
//! the token of one of two test games to the other, and proposes both saves together.

use std::collections::BTreeMap;
use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{self, BufRead as _, BufReader, ErrorKind, Write as _};
use std::os::unix::net::UnixStream;
use std::path::{Path, PathBuf};
use std::sync::mpsc::Receiver;

use anyhow::{Context, Result, bail, ensure};
use evdev::KeyCode;
use hearth_test_save::Pocket;
use serde::Deserialize;

use crate::controller::Press;

const PROPOSED: &str = "/run/hearth/proposed";

/// The file in the home directory that tells what the app saw and was answered.
const LOG: &str = "exchanges";

/// What the A button does, and the B button.
const MOVE: Press = Press::Button(KeyCode::BTN_SOUTH);
const LOOK: Press = Press::Button(KeyCode::BTN_EAST);

#[derive(Deserialize)]
struct About {
    title: String,
}

struct Exchange {
    games: PathBuf,
    proposed: PathBuf,
    log: PathBuf,
    hearth: BufReader<UnixStream>,
    /// The last save seen of each game, by the id of the game. That of a game taken back stays,
    /// as an app could keep it.
    saves: BTreeMap<String, Vec<u8>>,
}

/// Looks at the saves in `games`, then does what each of `presses` asks for.
pub fn run(home: &Path, games: &Path, presses: Receiver<Press>) -> Result<()> {
    ensure!(
        File::create(games.join("new")).is_err(),
        "the app can write beside the games it is given"
    );
    let socket = env::var_os("HEARTH_APP").context("HEARTH_APP is not set")?;
    let hearth = UnixStream::connect(socket).context("cannot connect to Hearth")?;
    let mut exchange = Exchange::open(games, Path::new(PROPOSED), &home.join(LOG), hearth)?;
    for press in presses {
        if press == MOVE {
            exchange.move_token()?;
        } else if press == LOOK {
            exchange.look("looked")?;
        }
    }
    bail!("nobody reads the controllers any more")
}

impl Exchange {
    fn open(games: &Path, proposed: &Path, log: &Path, hearth: UnixStream) -> Result<Self> {
        let mut exchange = Self {
            games: games.to_owned(),
            proposed: proposed.to_owned(),
            log: log.to_owned(),
            hearth: BufReader::new(hearth),
            saves: BTreeMap::new(),
        };
        exchange.look("opened")?;
        Ok(exchange)
    }

    /// Reads all that is in the directory of the games, and logs it after `event`: a line for
    /// each game, with its title, the moves that its save tells of and the token in it.
    fn look(&mut self, event: &str) -> Result<()> {
        let mut seen = Vec::new();
        for entry in fs::read_dir(&self.games).context("cannot list the games")? {
            let entry = entry?;
            let game = entry.path();
            let id = entry
                .file_name()
                .into_string()
                .ok()
                .context("the id of a game is not text")?;
            let about = fs::read_to_string(game.join("about.toml"))
                .with_context(|| format!("nothing is said about {id}"))?;
            let About { title } = toml::from_str(&about)?;
            read_files(&game.join("game"))
                .with_context(|| format!("the files of {title} cannot be read"))?;
            let save = match fs::read(game.join("save")) {
                Err(error) if error.kind() == ErrorKind::NotFound => {
                    seen.push(format!("sees\t{title}\n"));
                    continue;
                }
                save => save.with_context(|| format!("cannot read the save of {title}"))?,
            };
            let Pocket { token, moves } = pocket(&id, &save)?;
            seen.push(format!("sees\t{title}\t{moves}\t{token}\n"));
            self.saves.insert(id, save);
        }
        seen.sort_unstable();
        self.write(&format!("{event}\n{}", seen.concat()))
    }

    /// Moves the token from the game that has it to the other, and proposes both saves.
    fn move_token(&mut self) -> Result<()> {
        let mut pockets = Vec::new();
        for (id, save) in &self.saves {
            pockets.push(pocket(id, save)?);
        }
        let [first, second] = pockets.as_mut_slice() else {
            bail!("the app saw {} saves, and needs two", pockets.len());
        };
        std::mem::swap(&mut first.token, &mut second.token);
        let moves = first.moves.max(second.moves) + 1;
        let mut new = Vec::new();
        for ((id, save), pocket) in self.saves.iter().zip(&mut pockets) {
            let mut save = save.clone();
            pocket.moves = moves;
            pocket
                .put(&mut save)
                .with_context(|| format!("the save of {id} has no room"))?;
            fs::write(self.proposed.join(id), &save)
                .with_context(|| format!("cannot write the new save of {id}"))?;
            new.push((id.clone(), save));
        }
        let answer = self.propose()?;
        ensure!(
            fs::read_dir(&self.proposed)?.next().is_none(),
            "the saves that the app proposed are still there"
        );
        if answer == "kept" {
            for (id, save) in new {
                let present = fs::read(self.games.join(&id).join("save"))?;
                ensure!(present == save, "the save of {id} is not the one proposed");
            }
        }
        self.look(&answer)
    }

    /// Proposes the saves that were written, and waits for the answer: `kept`, or `refused` and
    /// the reason.
    fn propose(&mut self) -> Result<String> {
        self.hearth
            .get_mut()
            .write_all(b"propose-saves\n")
            .context("cannot propose the saves")?;
        loop {
            let mut line = String::new();
            let length = self.hearth.read_line(&mut line);
            ensure!(length? > 0, "Hearth closed the connection");
            if let Some(answer) = line.trim_end().strip_prefix("saves-") {
                return Ok(answer.to_owned());
            }
        }
    }

    /// Adds `text` to the log in one step, for a power cut to leave all of it or nothing.
    fn write(&self, text: &str) -> Result<()> {
        print!("{text}");
        OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.log)
            .and_then(|mut log| {
                log.write_all(text.as_bytes())?;
                log.sync_all()
            })
            .with_context(|| format!("cannot write {}", self.log.display()))
    }
}

fn pocket(id: &str, save: &[u8]) -> Result<Pocket> {
    Pocket::held(save).with_context(|| format!("the save of {id} is not that of a test game"))
}

/// Reads the files of a game, which has at least one.
fn read_files(directory: &Path) -> io::Result<()> {
    let mut read = 0;
    for file in fs::read_dir(directory)? {
        read += fs::read(file?.path())?.len();
    }
    match read {
        0 => Err(ErrorKind::UnexpectedEof.into()),
        _ => Ok(()),
    }
}

#[cfg(test)]
mod tests {
    use std::thread;

    use hearth_test_save::TOKEN;
    use tempfile::TempDir;

    use super::*;

    const FIRST: &str = "1111";
    const SECOND: &str = "2222";

    /// What stands for Hearth: the directories of an app that was given two games, and the other
    /// end of its socket.
    struct Hearth {
        dir: TempDir,
        socket: Option<UnixStream>,
    }

    impl Hearth {
        fn new() -> Result<(Self, Exchange)> {
            let dir = tempfile::tempdir()?;
            fs::create_dir(dir.path().join("proposed"))?;
            for (id, title, token) in [(FIRST, "First game", TOKEN), (SECOND, "Second game", "")] {
                let game = dir.path().join("games").join(id);
                fs::create_dir_all(game.join("game"))?;
                fs::write(game.join("game/game.gba"), "a game")?;
                fs::write(
                    game.join("about.toml"),
                    format!("title = \"{title}\"\nsystem = \"gba\"\n"),
                )?;
                let mut save = b"HRTH".to_vec();
                save.resize(1024, 0);
                Pocket {
                    token: token.to_owned(),
                    moves: 0,
                }
                .put(&mut save)
                .context("no room")?;
                fs::write(game.join("save"), save)?;
            }
            let (app, hearth) = UnixStream::pair()?;
            let path = |name| dir.path().join(name);
            let exchange =
                Exchange::open(&path("games"), &path("proposed"), &path("exchanges"), app)?;
            let hearth = Self {
                dir,
                socket: Some(hearth),
            };
            Ok((hearth, exchange))
        }

        fn save(&self, id: &str) -> PathBuf {
            self.dir.path().join("games").join(id).join("save")
        }

        /// Has the app move the token, and answers its proposal with `answer`, once the saves are
        /// in place if they are `kept`.
        fn answer(&mut self, exchange: &mut Exchange, answer: &str) -> Result<()> {
            let mut socket = self.socket.take().context("no connection")?;
            let proposed = self.dir.path().join("proposed");
            let saves = [FIRST, SECOND].map(|id| (proposed.join(id), self.save(id)));
            let is_kept = answer == "saves-kept";
            let answer = format!("button_labels xbox\n{answer}\n");
            let hearth = thread::spawn(move || -> Result<UnixStream> {
                let mut line = String::new();
                BufReader::new(socket.try_clone()?).read_line(&mut line)?;
                ensure!(line == "propose-saves\n", "the app said {line:?}");
                for (new, save) in saves {
                    if is_kept {
                        fs::copy(&new, save)?;
                    }
                    fs::remove_file(new)?;
                }
                socket.write_all(answer.as_bytes())?;
                Ok(socket)
            });
            exchange.move_token()?;
            let socket = hearth.join().ok().context("the thread failed")??;
            self.socket = Some(socket);
            Ok(())
        }

        fn log(&self) -> Result<String> {
            Ok(fs::read_to_string(self.dir.path().join("exchanges"))?)
        }
    }

    #[test]
    fn the_token_goes_to_the_other_game_and_back() -> Result<()> {
        let (mut hearth, mut exchange) = Hearth::new()?;
        hearth.answer(&mut exchange, "saves-kept")?;
        hearth.answer(&mut exchange, "saves-kept")?;
        assert_eq!(
            hearth.log()?,
            "opened\nsees\tFirst game\t0\tmoved by an app\nsees\tSecond game\t0\t\n\
             kept\nsees\tFirst game\t1\t\nsees\tSecond game\t1\tmoved by an app\n\
             kept\nsees\tFirst game\t2\tmoved by an app\nsees\tSecond game\t2\t\n"
        );
        Ok(())
    }

    #[test]
    fn a_game_taken_back_is_still_proposed_and_refused() -> Result<()> {
        let (mut hearth, mut exchange) = Hearth::new()?;
        fs::remove_file(hearth.save(SECOND))?;
        exchange.look("looked")?;
        hearth.answer(&mut exchange, "saves-refused access")?;
        assert_eq!(
            hearth.log()?,
            "opened\nsees\tFirst game\t0\tmoved by an app\nsees\tSecond game\t0\t\n\
             looked\nsees\tFirst game\t0\tmoved by an app\nsees\tSecond game\n\
             refused access\nsees\tFirst game\t0\tmoved by an app\nsees\tSecond game\n"
        );
        Ok(())
    }
}
