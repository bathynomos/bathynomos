//! The apps that read the saves of games
//! ([ADR 0089](../../../docs/adr/0089-saves-for-apps.md#what-a-recipe-says)).
//!
//! What an app read can be in its data, which stays when the app is updated, or removed and
//! installed again. As long as a profile has some, nothing with a network, nor a game, takes
//! the place of the app.

use hearth_games::{GameId, ProfileId};
use hearth_recipe::{Kind, Recipe};
use rusqlite::OptionalExtension;
use tracing::{error, warn};

use crate::library::{Library, Result, decoded};
use crate::saves::measure;

impl Library {
    /// Records that `app` is about to read saves of `profile`, whose data of it exists from
    /// then on. The caller holds `saves_lock`.
    pub(crate) fn add_save_reader(&self, app: &GameId, profile: &ProfileId) -> Result<()> {
        self.db().execute(
            "INSERT INTO save_readers (app) VALUES (?1) ON CONFLICT DO NOTHING",
            [app.to_string()],
        )?;
        self.make_save_dir(profile, app)?;
        Ok(())
    }

    /// Whether the program of `recipe` could tell others, or a game, what an app of the same id
    /// read in the saves of games.
    pub(crate) fn would_disclose_saves(&self, recipe: &Recipe) -> Result<bool> {
        if recipe.kind == Kind::App && !recipe.network {
            return Ok(false);
        }
        let id = GameId::of_recipe(&recipe.id);
        let is_reader = self
            .db()
            .query_row(
                "SELECT 1 FROM save_readers WHERE app = ?1",
                [id.to_string()],
                |_| Ok(()),
            )
            .optional()?
            .is_some();
        Ok(is_reader && self.has_data(&id)?)
    }

    /// Forgets the apps of which no profile has data any more. A failure is logged, and left to
    /// the next time. The caller holds `saves_lock`.
    pub(crate) fn forget_save_readers(&self) {
        let forgotten = self
            .save_readers()
            .and_then(|apps| apps.iter().try_for_each(|app| self.forget_save_reader(app)));
        if let Err(error) = forgotten {
            error!(%error, "cannot forget an app that read saves");
        }
    }

    fn forget_save_reader(&self, app: &GameId) -> Result<()> {
        if self.has_data(app)? {
            return Ok(());
        }
        // Folders without a file, which no page shows, could still tell something.
        for profile in self.profiles_with_saves()? {
            let dir = self.profile_saves_dir(&profile);
            let name = format!("{profile}-{app}");
            if let Some(removed) = self.set_aside(&dir, &app.to_string(), &name)? {
                warn!(%profile, %app, "deleting what is left of the data of an app");
                removed.delete()?;
            }
        }
        self.db()
            .execute("DELETE FROM save_readers WHERE app = ?1", [app.to_string()])?;
        Ok(())
    }

    fn save_readers(&self) -> Result<Vec<GameId>> {
        let db = self.db();
        let mut statement = db.prepare("SELECT app FROM save_readers")?;
        let rows = statement.query_map([], |row| decoded(row.get::<_, String>(0)))?;
        let mut apps = Vec::new();
        for row in rows {
            apps.extend(row?.and_then(|app| app.parse::<GameId>().ok()));
        }
        Ok(apps)
    }

    /// Whether a profile has data of `app`: files, or, while the app is in the library, the
    /// directory that its first opening created, since an engine then keeps a cache for it too.
    fn has_data(&self, app: &GameId) -> Result<bool> {
        let in_library = self.is_in_library(app)?;
        for profile in self.profiles_with_saves()? {
            let dir = self.save_dir(&profile, app);
            if dir.try_exists()? && (in_library || measure(&dir)?.is_some()) {
                return Ok(true);
            }
        }
        Ok(false)
    }
}
