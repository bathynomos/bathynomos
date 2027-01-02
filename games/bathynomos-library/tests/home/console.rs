//! A console on real directories, and what goes from one to another.

use std::fs;
use std::io::{self, Seek as _, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use bathynomos_container::{Medium, Snapshot};
use bathynomos_games::{GameId, ProfileId, SystemId};
use bathynomos_library::{
    DISC_READER, GameTypes, HomeStore, InstallerFailed, InstallerRun, InstallerRunner, Interrupt,
    Library, Place, ProfileAnswer,
};
use bathynomos_peer::{
    Device, GameKey, GameList, Item, Offer, PublicKey, Reception, SMALL_FILE, SecretKey, Store as _,
};
use tempfile::TempDir;

use crate::installer::{shortcut_at, write_in};
use crate::program::program;

pub type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

pub struct Console {
    pub dir: TempDir,
    pub library: Arc<Library>,
    pub store: HomeStore,
    pub player: ProfileId,
}

fn open(root: &Path) -> TestResult<Arc<Library>> {
    let library = Library::open(
        &root.join("data"),
        &root.join("catalog"),
        Path::new(DISC_READER),
    )?;
    Ok(Arc::new(library.with_installers(QuestInstaller)))
}

/// What every installer of a drive does: it installs Quest.
struct QuestInstaller;

impl QuestInstaller {
    fn install(run: &InstallerRun<'_>) -> TestResult {
        let link = "ProgramData/Quest.lnk";
        let noted = shortcut_at(link, "Quest", "Games/Quest", "quest.exe");
        write_in(
            &run.staging_dir.join("setup/drive_c"),
            &[
                ("Games/Quest/quest.exe", &program(0x200)),
                (link, b"quest.exe"),
                ("proton_shortcuts/Quest.desktop", noted.as_bytes()),
            ],
        )?;
        let programs = "[[programs]]\nname = \"Quest\"\nversion = \"1.0\"\n\
                        folder = \"drive_c/Games/Quest\"\n";
        fs::write(run.staging_dir.join("programs.toml"), programs)?;
        Ok(())
    }
}

impl InstallerRunner for QuestInstaller {
    fn run(
        &self,
        run: InstallerRun<'_>,
        _: &mut dyn FnMut(u32),
        _: &dyn Fn() -> bool,
    ) -> Result<(), InstallerFailed> {
        Self::install(&run).map_err(|_| InstallerFailed::Ended)
    }
}

impl Console {
    pub fn new(name: &str) -> TestResult<Self> {
        let dir = tempfile::tempdir()?;
        fs::create_dir(dir.path().join("data"))?;
        fs::create_dir(dir.path().join("drive"))?;
        let library = open(dir.path())?;
        assert!(library.set_device_name(name)?);
        let player = library.create_profile("cat")?.id;
        Ok(Self {
            dir,
            store: HomeStore::new(Arc::clone(&library)),
            library,
            player,
        })
    }

    /// The console after a power cut, and `change` to its data.
    pub fn after_a_cut(self, change: impl FnOnce(&Path) -> TestResult) -> TestResult<Self> {
        self.restarted(|data| {
            let open = data.join("home/open.json");
            if open.exists() {
                let mut stored: serde_json::Value = serde_json::from_slice(&fs::read(&open)?)?;
                stored["boot"] = "before".into();
                fs::write(open, serde_json::to_vec(&stored)?)?;
            }
            change(data)
        })
    }

    /// The console once its shell started again, after `change` to its data. The games go on.
    pub fn restarted(self, change: impl FnOnce(&Path) -> TestResult) -> TestResult<Self> {
        let Self {
            dir,
            library,
            store,
            player,
        } = self;
        drop((library, store));
        change(&dir.path().join("data"))?;
        let library = open(dir.path())?;
        Ok(Self {
            dir,
            store: HomeStore::new(Arc::clone(&library)),
            library,
            player,
        })
    }

    pub fn data(&self) -> PathBuf {
        self.dir.path().join("data")
    }

    pub fn key(&self) -> TestResult<PublicKey> {
        Ok(self.library.home_key()?)
    }

    /// The key that names this console, as its file has it.
    pub fn identity(&self) -> TestResult<SecretKey> {
        let file = fs::read(self.data().join("home/device.json"))?;
        let stored: serde_json::Value = serde_json::from_slice(&file)?;
        let digits = stored["identity"].as_str().ok_or("no key")?;
        let bytes = digits
            .as_bytes()
            .chunks(2)
            .map(|pair| Ok(u8::from_str_radix(str::from_utf8(pair)?, 16)?));
        Ok(SecretKey::from_pkcs8(
            &bytes.collect::<TestResult<Vec<_>>>()?,
        )?)
    }

    /// What this console tells of its games.
    pub fn list(&self) -> TestResult<GameList> {
        let key = self.key()?;
        let signed = self.store.games(&key)?.ok_or("no list")?;
        Ok(GameList::said_by(&key, &signed).ok_or("not its own list")?)
    }

    pub fn device(&self) -> TestResult<Device> {
        let introduction = self.library.introduction()?;
        Ok(Device {
            key: introduction.key,
            transport: self.library.home_transport()?.public(),
            kind: introduction.kind,
            name: introduction.name,
            proof: introduction.proof,
            version: 0,
        })
    }

    /// Imports `files` from a drive that has nothing else, and gives the only game that they
    /// are, or that they change.
    pub fn import(&self, files: &[(&str, &[u8])], system: SystemId) -> TestResult<GameId> {
        let drive = self.dir.path().join("drive");
        fs::remove_dir_all(&drive)?;
        for (path, bytes) in files {
            let path = drive.join(path);
            fs::create_dir_all(path.parent().ok_or("no parent")?)?;
            fs::write(path, bytes)?;
        }
        let found = self
            .library
            .scan(
                &[drive],
                &GameTypes::known(&[system]),
                &Interrupt::new(),
                |_| {},
            )?
            .ok_or("interrupted")?;
        let report = self
            .library
            .import(&found.games, Place::Console, &Interrupt::new(), |_| {});
        match [&report.imported[..], &report.updated[..]].concat()[..] {
            [game] => Ok(game),
            _ => Err(format!("{report:?} {:?}", found.refused).into()),
        }
    }

    /// A game of the console, another one for each `number`.
    pub fn import_gba(&self, number: u8) -> TestResult<GameId> {
        self.import(&[("Quest.gba", &[number; 4096])], SystemId::Gba)
    }

    pub fn save_dir(&self, game: &GameId) -> PathBuf {
        self.data()
            .join("saves")
            .join(self.player.to_string())
            .join(game.to_string())
    }

    /// Plays `game` for an hour, in which `progress` is saved.
    pub fn play(&self, game: &GameId, progress: &[u8]) -> TestResult {
        let session = self
            .library
            .begin_session(&self.player, game)?
            .ok_or("no such profile")?;
        write_save(&session.save_dir, progress, 0)?;
        self.library.record_session(
            &self.player,
            game,
            SystemTime::now(),
            Duration::from_secs(3600),
        )?;
        self.library.end_session(&self.player, game, true)?;
        Ok(())
    }

    /// What the engine would load.
    pub fn progress(&self, game: &GameId) -> TestResult<Option<Vec<u8>>> {
        read_save(&self.save_dir(game))
    }

    /// The game with this id as the console tells of it.
    pub fn listed(&self, game: &GameId) -> TestResult<GameKey> {
        self.library.list_games(&|| false)?;
        let list = self.list()?;
        let listed = list
            .games
            .into_iter()
            .find(|listed| listed.key.game == *game);
        Ok(listed.ok_or("the game is not told of")?.key)
    }

    /// Takes all that `other` has to give, but for games.
    pub fn learn_from(&self, other: &Self) -> TestResult {
        let (to, from) = (&self.store, &other.store);
        to.learn_devices(from.devices()?)?;
        to.learn_players(from.players()?)?;
        to.learn_marks(from.marks()?)?;
        to.learn_layouts(from.layouts()?)?;
        let known = to.overview()?.games;
        for (device, revision) in from.overview()?.games {
            if known.get(&device).is_none_or(|known| *known < revision)
                && let Some(list) = from.games(&device)?
            {
                to.learn_games(&device, list)?;
            }
            for game in to.lacking_covers(&device)? {
                if let Some(cover) = from.cover(&game, bathynomos_peer::CoverSize::Small)? {
                    to.learn_cover(&game, bathynomos_peer::CoverSize::Small, cover)?;
                }
            }
        }
        for key in to.lacking(&other.key()?, from.saves()?)? {
            self.fetch(other, &Item::Save(key))?;
        }
        Ok(())
    }

    /// Takes one save or one game from `other`.
    pub fn fetch(&self, other: &Self, item: &Item) -> TestResult<Reception> {
        let offer = other.store.offer(item)?.ok_or("not there any more")?;
        self.take(other, offer)
    }

    pub fn take(&self, other: &Self, offer: Offer) -> TestResult<Reception> {
        let item = offer.item();
        let reception = self.store.receive(&other.key()?, offer)?;
        let Reception::Missing(missing) = &reception else {
            return Ok(reception);
        };
        let (small, large): (Vec<_>, Vec<_>) =
            (missing.iter()).partition(|file| file.size <= SMALL_FILE);
        for files in small.chunks(3) {
            let digests: Vec<_> = files.iter().map(|file| file.digest).collect();
            let bytes = other.store.small_files(&item, &digests)?;
            self.store.learn_small_files(&item, &digests, bytes)?;
        }
        for file in large {
            let mut source = other.store.source(&item, &file.digest)?;
            source.seek(SeekFrom::Start(file.held))?;
            io::copy(&mut source, &mut self.store.sink(&item, &file.digest)?)?;
            self.store.received(&item, &file.digest)?;
        }
        self.store.commit(&item)?;
        Ok(reception)
    }
}

/// Writes the container of a save whose clock shows `clock`, as an engine does.
pub fn write_save(dir: &Path, progress: &[u8], clock: u8) -> TestResult {
    let mut store = bathynomos_container::Store::open(dir)?;
    let mut media = Snapshot::default();
    media.update(Medium::SaveRam, progress, 0);
    media.update(Medium::Rtc, &[clock], 0);
    store.commit(&media)?;
    Ok(())
}

pub fn read_save(dir: &Path) -> TestResult<Option<Vec<u8>>> {
    Ok(bathynomos_container::newest(dir)?
        .and_then(|(_, media)| media.get(Medium::SaveRam).map(<[u8]>::to_vec)))
}

/// Two consoles of one home whose players are the same person.
pub fn home() -> TestResult<(Console, Console)> {
    let (salon, bedroom) = paired()?;
    salon
        .library
        .answer_for_profile(&salon.player, ProfileAnswer::Add)?;
    bedroom.learn_from(&salon)?;
    assert!(
        bedroom
            .library
            .answer_for_profile(&bedroom.player, ProfileAnswer::SameAs(salon.player))?
    );
    salon.learn_from(&bedroom)?;
    Ok((salon, bedroom))
}

/// Two consoles that were just paired, and asked nothing yet.
pub fn paired() -> TestResult<(Console, Console)> {
    let (salon, bedroom) = (Console::new("Salon")?, Console::new("Bedroom")?);
    let (first, second) = (salon.device()?, bedroom.device()?);
    salon
        .library
        .change_devices(|list, key| list.add(key, &second))??;
    bedroom
        .library
        .change_devices(|list, key| list.add(key, &first))??;
    Ok((salon, bedroom))
}

/// Brings both up to date, whichever asks first.
pub fn exchange(a: &Console, b: &Console) -> TestResult {
    a.learn_from(b)?;
    b.learn_from(a)?;
    a.learn_from(b)
}

/// Checks that two consoles which are up to date have nothing more to tell each other.
pub fn assert_settled(a: &Console, b: &Console) -> TestResult {
    let before = (a.store.overview()?, b.store.overview()?);
    exchange(a, b)?;
    assert_eq!((a.store.overview()?, b.store.overview()?), before);
    Ok(())
}
