//! Running a plugin on the files of the player, or on what the plugin before gave.

use std::collections::BTreeMap;
use std::fs;
use std::io::{self, BufRead as _, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{ExitStatus, Stdio};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError};
use std::thread;
use std::time::Duration;

use bathynomos_game_files::interrupt::Interrupt;
use bathynomos_id::{is_bidi_format, is_storable};
#[cfg(unix)]
use process_wrap::std::ProcessGroup;
use process_wrap::std::{ChildWrapper, CommandWrap, KillOnDrop};
#[cfg(windows)]
use process_wrap::std::{CreationFlags, JobObject};
use serde::{Deserialize, Serialize};
use tracing::{info, warn};

use super::manifest::Value;
use super::store::Plugin;

/// How often the end of the plugin and a stop are looked for.
const POLL: Duration = Duration::from_millis(50);

/// How long a plugin that has ended may still be heard: what it wrote is on its way.
const LAST_WORDS: Duration = Duration::from_secs(1);

/// Longest line of a plugin that is read, in bytes.
const LINE_LIMIT: u64 = 64 * 1024;

/// Most lines that wait to be read.
const WAITING_LINES: usize = 64;

/// Longest error of a plugin that is shown, in characters.
const ERROR_LIMIT: usize = 300;

const SETTINGS: &str = "settings.json";

/// Why a plugin did not do its part.
#[derive(Debug, thiserror::Error)]
pub enum RunError {
    #[error("stopped")]
    Stopped,
    #[error("the plugin is not made for this computer")]
    NotForThisComputer,
    #[error("the plugin cannot be started")]
    Start(#[source] io::Error),
    /// The sentence of the plugin, in the language of the player.
    #[error("{0}")]
    Said(String),
    #[error("the plugin stopped without saying why")]
    Silent,
    #[error(transparent)]
    Io(#[from] io::Error),
}

/// What a plugin proposes to call a game.
#[derive(Clone, PartialEq, Eq, Debug, Default)]
pub struct Proposal {
    pub title: Option<String>,
    /// An image among what it gave.
    pub cover: Option<PathBuf>,
}

/// One call of a plugin.
#[derive(Clone, Copy, Debug)]
pub(super) struct Call<'a> {
    pub plugin: &'a Plugin,
    /// Files of the player, or the folders that the plugin before gave.
    pub inputs: &'a [PathBuf],
    /// Exists and is empty.
    pub output: &'a Path,
    /// For its temporary files: exists and is empty too.
    pub work: &'a Path,
    /// That of the player, such as `fr`.
    pub language: &'a str,
}

/// What a plugin is told, beside the paths.
#[derive(Serialize)]
struct Settings<'a> {
    options: BTreeMap<&'a str, &'a Value>,
    files: BTreeMap<&'a str, &'a Path>,
}

/// A line of a plugin.
#[derive(Deserialize, Default)]
struct Message {
    progress: Option<f64>,
    title: Option<String>,
    cover: Option<String>,
    error: Option<String>,
}

impl Call<'_> {
    /// Runs the plugin to its end. `progress` gets how much is done, from 0 to 1. When
    /// `interrupt` is set, the plugin and the programs that it started are ended at once.
    pub(super) fn run(
        self,
        interrupt: &Interrupt,
        progress: &mut dyn FnMut(f64),
    ) -> Result<Proposal, RunError> {
        let settings = self.work.join(SETTINGS);
        fs::write(
            &settings,
            serde_json::to_vec(&self.settings()).map_err(io::Error::from)?,
        )?;
        let mut child = self.start(&settings)?;
        let (sender, lines) = mpsc::sync_channel(WAITING_LINES);
        if let Some(output) = child.stdout().take() {
            hear(output, move |line| sender.send(line).is_ok())?;
        }
        if let Some(errors) = child.stderr().take() {
            let id = self.plugin.manifest.id.clone();
            hear(errors, move |line| {
                info!(plugin = id, "{}", String::from_utf8_lossy(&line));
                true
            })?;
        }
        let mut listener = Listener {
            call: self,
            proposal: Proposal::default(),
            error: None,
            progress,
        };
        let status = listener.follow(child.as_mut(), &lines, interrupt);
        // Those that it started and left behind too. There may be none.
        let _ = child.start_kill();
        let status = status?.ok_or(RunError::Stopped)?;
        listener.hear_last(&lines);
        if status.success() {
            return Ok(listener.proposal);
        }
        warn!(plugin = self.plugin.manifest.id, %status, "a plugin failed");
        Err(listener.error.map_or(RunError::Silent, RunError::Said))
    }

    fn settings(&self) -> Settings<'_> {
        let Plugin { manifest, .. } = self.plugin;
        let options = manifest.options.iter();
        let files = manifest.files.iter();
        Settings {
            options: options
                .map(|option| (option.id.as_str(), self.plugin.value(option)))
                .collect(),
            files: files
                .filter_map(|asked| Some((asked.id.as_str(), self.plugin.file(asked)?)))
                .collect(),
        }
    }

    fn start(&self, settings: &Path) -> Result<Box<dyn ChildWrapper>, RunError> {
        let folder = self.plugin.folder.to_string_lossy();
        let exec = self.plugin.manifest.exec.as_ref();
        let mut exec = exec
            .ok_or(RunError::NotForThisComputer)?
            .iter()
            .map(|argument| argument.replace("{plugin_dir}", &folder));
        let program = exec.next().ok_or(RunError::NotForThisComputer)?;
        let mut command = CommandWrap::with_new(program, |command| {
            command
                .args(exec)
                .arg(self.output)
                .args(self.inputs)
                .current_dir(self.work)
                .env("BATHYNOMOS_SETTINGS", settings)
                .env("BATHYNOMOS_LANGUAGE", self.language)
                .stdin(Stdio::null())
                .stdout(Stdio::piped())
                .stderr(Stdio::piped());
        });
        command.wrap(KillOnDrop);
        #[cfg(unix)]
        command.wrap(ProcessGroup::leader());
        #[cfg(windows)]
        command
            .wrap(CreationFlags(
                windows_sys::Win32::System::Threading::CREATE_NO_WINDOW,
            ))
            .wrap(JobObject);
        command.spawn().map_err(RunError::Start)
    }
}

/// Makes sense of what a plugin writes.
struct Listener<'a> {
    call: Call<'a>,
    proposal: Proposal,
    error: Option<String>,
    progress: &'a mut dyn FnMut(f64),
}

impl Listener<'_> {
    /// Listens until the plugin ends, which gives its status, or until it is to be ended.
    fn follow(
        &mut self,
        child: &mut dyn ChildWrapper,
        lines: &Receiver<Vec<u8>>,
        interrupt: &Interrupt,
    ) -> io::Result<Option<ExitStatus>> {
        loop {
            if interrupt.get().is_some() {
                return Ok(None);
            }
            match lines.recv_timeout(POLL) {
                Ok(line) => self.take(&line),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => {
                    interrupt.wait(POLL);
                }
            }
            // The plugin itself: a program that it left behind is not waited for.
            if let Some(status) = child.inner_mut().try_wait()? {
                return Ok(Some(status));
            }
        }
    }

    fn hear_last(&mut self, lines: &Receiver<Vec<u8>>) {
        while let Ok(line) = lines.recv_timeout(LAST_WORDS) {
            self.take(&line);
        }
    }

    fn take(&mut self, line: &[u8]) {
        let Ok(message) = serde_json::from_slice::<Message>(line) else {
            let id = &self.call.plugin.manifest.id;
            info!(plugin = id, "{}", String::from_utf8_lossy(line));
            return;
        };
        if let Some(done) = message.progress.filter(|done| done.is_finite()) {
            (self.progress)(done.clamp(0.0, 1.0));
        }
        if message.title.is_some() {
            self.proposal.title = message.title;
        }
        if let Some(cover) = message.cover.filter(|cover| is_storable(cover)) {
            self.proposal.cover = Some(self.call.output.join(cover));
        }
        if let Some(error) = message.error {
            let shown = |c: &char| !c.is_control() && !is_bidi_format(*c);
            self.error = Some(error.chars().filter(shown).take(ERROR_LIMIT).collect());
        }
    }
}

/// Gives each line of `source` to `each` until it says that nobody listens any more, in a
/// thread of its own, which a program that keeps `source` open can hold.
fn hear(
    source: impl Read + Send + 'static,
    each: impl Fn(Vec<u8>) -> bool + Send + 'static,
) -> io::Result<()> {
    thread::Builder::new()
        .name("plugin".into())
        .spawn(move || {
            let mut source = BufReader::new(source);
            loop {
                let mut line = Vec::new();
                match source
                    .by_ref()
                    .take(LINE_LIMIT)
                    .read_until(b'\n', &mut line)
                {
                    Ok(1..) => {
                        if !each(line.trim_ascii_end().to_vec()) {
                            break;
                        }
                    }
                    Ok(0) | Err(_) => break,
                }
            }
        })?;
    Ok(())
}
