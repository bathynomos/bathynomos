//! The list of what the player asked to bring to the console, rows of the library database
//! ([ADR 0051](../../../docs/adr/0051-one-place-to-add-games-and-apps.md)).
//!
//! A row holds what a restart must not lose: what was asked, and whether the player or a
//! failure holds it back. Whether a transfer has its turn, or waits for its origin, is
//! known only while the console runs.

use std::fmt;
use std::num::ParseIntError;
use std::str::FromStr;

use rusqlite::types::Type;
use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::downloads;
use crate::library::{Error, Library, Result, decoded, sql_size};
use crate::places::Place;

/// The id of a transfer, never given again.
#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord, Debug)]
pub struct TransferId(i64);

impl TransferId {
    pub fn number(self) -> i64 {
        self.0
    }
}

impl FromStr for TransferId {
    type Err = ParseIntError;

    fn from_str(id: &str) -> std::result::Result<Self, Self::Err> {
        id.parse().map(Self)
    }
}

impl fmt::Display for TransferId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// What the bytes of a transfer come through. One transfer of each runs at a time.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Carrier {
    Drive,
    Network,
}

impl Carrier {
    const ALL: [Self; 2] = [Self::Drive, Self::Network];

    const fn name(self) -> &'static str {
        match self {
            Self::Drive => "drive",
            Self::Network => "network",
        }
    }
}

/// What an origin asks the list to bring.
#[derive(Clone, PartialEq, Eq, Debug)]
pub struct TransferRequest {
    pub title: String,
    /// The image file of its cover.
    pub cover: Option<Vec<u8>>,
    /// The name of the origin, as the player knows it.
    pub origin: String,
    /// What the origin needs to find it again, which only the origin reads.
    pub subject: String,
    pub carrier: Carrier,
    /// Whether it goes on from where it stopped.
    pub resumable: bool,
    /// Where what it brings goes.
    pub place: Place,
    /// Bytes to receive.
    pub size: u64,
    /// Bytes it writes there in all, what it unpacks included.
    pub room: u64,
    /// What holds it back from the start.
    pub hold: Option<Hold>,
}

/// What the player has to do for a transfer to go on.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Need {
    /// Files of the player that the preparation accepts.
    OtherFiles,
    /// The drive that holds what is missing.
    Drive,
    /// The drive for games where it goes, or that it takes a game from.
    GamesDrive,
    /// Answers to the questions of an installer.
    Answer,
}

/// Why a transfer failed.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum TransferFailure {
    DamagedFile,
    NotEnoughSpace,
    NeedsNewerBathynomos,
    UnreadableDrive,
    /// The server does not answer a console that has a network, or lacks the file.
    NotDownloaded,
    /// Another took the place of the recipe in the list of BathynomOS's own apps.
    Outdated,
    /// The list of BathynomOS's own apps has it no more.
    Withdrawn,
    CannotPrepare,
    /// Its installer failed.
    NotInstalled,
    /// What it installed does not go with the game that it is for, or that game is gone.
    DoesNotGoWith,
    /// It is an engine, and another that the console has takes the same games.
    SameGames,
}

/// What holds a transfer back until the player acts.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Hold {
    Paused,
    Needs(Need),
    Failed(TransferFailure),
}

impl Hold {
    pub const ALL: [Self; 16] = [
        Self::Paused,
        Self::Needs(Need::OtherFiles),
        Self::Needs(Need::Drive),
        Self::Needs(Need::GamesDrive),
        Self::Needs(Need::Answer),
        Self::Failed(TransferFailure::DamagedFile),
        Self::Failed(TransferFailure::NotEnoughSpace),
        Self::Failed(TransferFailure::NeedsNewerBathynomos),
        Self::Failed(TransferFailure::UnreadableDrive),
        Self::Failed(TransferFailure::NotDownloaded),
        Self::Failed(TransferFailure::Outdated),
        Self::Failed(TransferFailure::Withdrawn),
        Self::Failed(TransferFailure::CannotPrepare),
        Self::Failed(TransferFailure::NotInstalled),
        Self::Failed(TransferFailure::DoesNotGoWith),
        Self::Failed(TransferFailure::SameGames),
    ];

    const fn name(self) -> &'static str {
        match self {
            Self::Paused => "paused",
            Self::Needs(Need::OtherFiles) => "needs-other-files",
            Self::Needs(Need::Drive) => "needs-drive",
            Self::Needs(Need::GamesDrive) => "needs-games-drive",
            Self::Needs(Need::Answer) => "needs-answer",
            Self::Failed(TransferFailure::DamagedFile) => "damaged-file",
            Self::Failed(TransferFailure::NotEnoughSpace) => "not-enough-space",
            Self::Failed(TransferFailure::NeedsNewerBathynomos) => "needs-newer-bathynomos",
            Self::Failed(TransferFailure::UnreadableDrive) => "unreadable-drive",
            Self::Failed(TransferFailure::NotDownloaded) => "not-downloaded",
            Self::Failed(TransferFailure::Outdated) => "outdated",
            Self::Failed(TransferFailure::Withdrawn) => "withdrawn",
            Self::Failed(TransferFailure::CannotPrepare) => "cannot-prepare",
            Self::Failed(TransferFailure::NotInstalled) => "not-installed",
            Self::Failed(TransferFailure::DoesNotGoWith) => "does-not-go-with",
            Self::Failed(TransferFailure::SameGames) => "same-games",
        }
    }
}

/// How far a transfer is.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub struct TransferProgress {
    /// Bytes received.
    pub received: u64,
    /// Bytes it has still to write where it goes.
    pub to_write: u64,
}

impl TransferProgress {
    /// That of a transfer whose next run starts over.
    pub fn from_the_start(self) -> Self {
        Self {
            received: 0,
            to_write: self.received.saturating_add(self.to_write),
        }
    }
}

/// An entry of the list.
#[derive(Clone, PartialEq, Eq, Hash, Debug)]
pub struct Transfer {
    pub id: TransferId,
    pub title: String,
    pub has_cover: bool,
    pub origin: String,
    pub subject: String,
    pub carrier: Carrier,
    pub resumable: bool,
    pub place: Place,
    pub size: u64,
    pub progress: TransferProgress,
    /// `None` for one that goes on by itself.
    pub hold: Option<Hold>,
}

const COLUMNS: &str = "id, title, cover IS NOT NULL, origin, subject, carrier, resumable, size, \
                       received, to_write, hold, drive";

impl Library {
    /// The transfers: those put first, the last one first, then the others in the order they
    /// were asked. A row that does not decode is left out.
    pub fn transfers(&self) -> Result<Vec<Transfer>> {
        Ok(listed(&self.db())?)
    }

    /// Bytes that the transfers of the list have still to write at `place`.
    pub(crate) fn promised(&self, place: Place) -> Result<u64> {
        Ok(to_write(&self.db(), place)?)
    }

    /// Adds a transfer at the end of the list. `None` when it does not fit where it goes,
    /// with what the others and an import that runs have still to write there and what games
    /// leave free. Otherwise it takes the place of the transfers `replaced`, whose
    /// room it can use, with that of their downloads, which are deleted.
    pub fn add_transfer(
        &self,
        request: &TransferRequest,
        replaced: &[TransferId],
    ) -> Result<Option<Transfer>> {
        self.add_transfer_with(request, replaced, 0, |_| Ok(()))
    }

    /// Adds a transfer that is in the list only if `prepare` can do what it needs. `there` is
    /// how much it takes over of what one of `replaced` received.
    pub(crate) fn add_transfer_with<E: From<Error>>(
        &self,
        request: &TransferRequest,
        replaced: &[TransferId],
        there: u64,
        prepare: impl FnOnce(TransferId) -> std::result::Result<(), E>,
    ) -> std::result::Result<Option<Transfer>, E> {
        let added = self.insert_transfer(request, replaced, there, prepare)?;
        if added.is_some() {
            for id in replaced {
                self.delete_downloads(*id);
            }
        }
        Ok(added)
    }

    fn insert_transfer<E: From<Error>>(
        &self,
        request: &TransferRequest,
        replaced: &[TransferId],
        there: u64,
        prepare: impl FnOnce(TransferId) -> std::result::Result<(), E>,
    ) -> std::result::Result<Option<Transfer>, E> {
        let root = self.root_of(request.place).ok_or(Error::DriveAway)?;
        let mut free = self.space_beside_import(&root)?;
        for id in replaced {
            let kept = downloads::kept_by(*id, &root);
            free = free.saturating_add(kept.unwrap_or_default());
        }
        let mut db = self.db();
        let transaction = db.transaction().map_err(Error::from)?;
        for id in replaced {
            transaction
                .execute("DELETE FROM transfers WHERE id = ?1", [id.0])
                .map_err(Error::from)?;
        }
        let needed = request
            .room
            .saturating_add(to_write(&transaction, request.place).map_err(Error::from)?)
            .saturating_add(request.place.reserve());
        // One held back before it takes any room waits, however full the place is.
        if request.room > 0 && needed > free {
            return Ok(None);
        }
        let transfer = transaction
            .query_row(
                &format!(
                    "INSERT INTO transfers
                     (title, cover, origin, subject, carrier, resumable, size, received,
                      to_write, drive, hold)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)
                     RETURNING {COLUMNS}"
                ),
                params![
                    request.title,
                    request.cover,
                    request.origin,
                    request.subject,
                    request.carrier.name(),
                    request.resumable,
                    sql_size(request.size),
                    sql_size(there),
                    sql_size(request.room.saturating_sub(there)),
                    match request.place {
                        Place::Console => None,
                        Place::Drive(id) => Some(id.to_string()),
                    },
                    request.hold.map(Hold::name),
                ],
                transfer_of_row,
            )
            .map_err(Error::from)?;
        prepare(transfer.id)?;
        transaction.commit().map_err(Error::from)?;
        Ok(Some(transfer))
    }

    /// Records what carries a transfer and what holds it back. False when the list has no
    /// such transfer.
    pub fn record_transfer(
        &self,
        id: TransferId,
        carrier: Carrier,
        hold: Option<Hold>,
    ) -> Result<bool> {
        let changed = self.db().execute(
            "UPDATE transfers SET carrier = ?2, hold = ?3 WHERE id = ?1",
            params![id.0, carrier.name(), hold.map(Hold::name)],
        )?;
        Ok(changed == 1)
    }

    /// Puts a transfer before all the others. False when the list has no such transfer.
    pub fn put_transfer_first(&self, id: TransferId) -> Result<bool> {
        let changed = self.db().execute(
            "INSERT OR REPLACE INTO transfers_first (transfer)
             SELECT id FROM transfers WHERE id = ?1",
            [id.0],
        )?;
        Ok(changed == 1)
    }

    /// Records what a transfer that waits asks for from now on, and what holds it back. False
    /// when the list has no such transfer.
    pub fn hold_again(&self, id: TransferId, subject: &str, hold: Hold) -> Result<bool> {
        let changed = self.db().execute(
            "UPDATE transfers SET subject = ?2, hold = ?3 WHERE id = ?1",
            params![id.0, subject, hold.name()],
        )?;
        Ok(changed == 1)
    }

    /// Records how far a transfer is. False when the list has no such transfer.
    pub fn record_progress(&self, id: TransferId, progress: TransferProgress) -> Result<bool> {
        let changed = self.db().execute(
            "UPDATE transfers SET received = ?2, to_write = ?3 WHERE id = ?1",
            params![
                id.0,
                sql_size(progress.received),
                sql_size(progress.to_write),
            ],
        )?;
        Ok(changed == 1)
    }

    /// Takes a transfer that no longer runs off the list, with what it downloaded. False
    /// when the list has no such transfer.
    pub fn remove_transfer(&self, id: TransferId) -> Result<bool> {
        let removed = self
            .db()
            .execute("DELETE FROM transfers WHERE id = ?1", [id.0])?;
        self.delete_downloads(id);
        Ok(removed == 1)
    }

    pub fn transfer(&self, id: TransferId) -> Result<Option<Transfer>> {
        let transfer = self
            .db()
            .query_row(
                &format!("SELECT {COLUMNS} FROM transfers WHERE id = ?1"),
                [id.0],
                transfer_of_row,
            )
            .optional()?;
        Ok(transfer)
    }

    /// The image file of the cover of a transfer.
    pub fn transfer_cover(&self, id: TransferId) -> Result<Option<Vec<u8>>> {
        let cover = self
            .db()
            .query_row("SELECT cover FROM transfers WHERE id = ?1", [id.0], |row| {
                row.get(0)
            })
            .optional()?;
        Ok(cover.flatten())
    }
}

fn listed(db: &Connection) -> rusqlite::Result<Vec<Transfer>> {
    db.prepare(&format!(
        "SELECT {COLUMNS} FROM transfers
         LEFT JOIN transfers_first ON transfer = id
         ORDER BY rank DESC NULLS LAST, id"
    ))?
    .query_map([], |row| decoded(transfer_of_row(row)))?
    .filter_map(rusqlite::Result::transpose)
    .collect()
}

fn to_write(db: &Connection, place: Place) -> rusqlite::Result<u64> {
    let transfers = listed(db)?.into_iter();
    Ok(transfers
        .filter(|transfer| transfer.place == place)
        .map(|transfer| transfer.progress.to_write)
        .fold(0, u64::saturating_add))
}

fn transfer_of_row(row: &Row<'_>) -> rusqlite::Result<Transfer> {
    let unknown = |index: usize, name: &str| {
        rusqlite::Error::FromSqlConversionFailure(
            index,
            Type::Text,
            format!("unknown value {name:?}").into(),
        )
    };
    let bytes = |index: usize| {
        let size: i64 = row.get(index)?;
        u64::try_from(size).map_err(|_| rusqlite::Error::IntegralValueOutOfRange(index, size))
    };
    let carrier: String = row.get(5)?;
    let hold: Option<String> = row.get(10)?;
    let drive: Option<String> = row.get(11)?;
    Ok(Transfer {
        id: TransferId(row.get(0)?),
        title: row.get(1)?,
        has_cover: row.get(2)?,
        origin: row.get(3)?,
        subject: row.get(4)?,
        carrier: Carrier::ALL
            .into_iter()
            .find(|known| known.name() == carrier)
            .ok_or_else(|| unknown(5, &carrier))?,
        resumable: row.get(6)?,
        place: match drive {
            None => Place::Console,
            Some(drive) => drive
                .parse()
                .map(Place::Drive)
                .map_err(|_| unknown(11, &drive))?,
        },
        size: bytes(7)?,
        progress: TransferProgress {
            received: bytes(8)?,
            to_write: bytes(9)?,
        },
        hold: hold
            .map(|hold| {
                Hold::ALL
                    .into_iter()
                    .find(|known| known.name() == hold)
                    .ok_or_else(|| unknown(10, &hold))
            })
            .transpose()?,
    })
}
