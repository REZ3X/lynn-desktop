use rusqlite::{Connection, OptionalExtension};
use serde::Serialize;
use std::path::Path;

#[derive(Clone, Copy, Default, Serialize)]
pub struct CompanionPreferences {
    pub paused: bool,
    pub quiet: bool,
}

impl CompanionPreferences {
    pub fn load(path: &Path) -> rusqlite::Result<Self> {
        let db = open(path)?;
        Ok(db
            .query_row(
                "SELECT paused, quiet FROM companion_preferences WHERE id = 1",
                [],
                |row| {
                    Ok(Self {
                        paused: row.get(0)?,
                        quiet: row.get(1)?,
                    })
                },
            )
            .optional()?
            .unwrap_or_default())
    }

    pub fn save(self, path: &Path) -> rusqlite::Result<()> {
        let db = open(path)?;
        db.execute(
            "INSERT INTO companion_preferences (id, paused, quiet) VALUES (1, ?1, ?2)
            ON CONFLICT (id) DO UPDATE SET paused = excluded.paused, quiet = excluded.quiet",
            (self.paused, self.quiet),
        )?;
        Ok(())
    }
}

fn open(path: &Path) -> rusqlite::Result<Connection> {
    let db = Connection::open(path)?;
    db.execute_batch(
        "CREATE TABLE IF NOT EXISTS companion_preferences (
        id INTEGER PRIMARY KEY CHECK (id = 1),
        paused INTEGER NOT NULL,
        quiet INTEGER NOT NULL
    );",
    )?;
    Ok(db)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quiet_and_pause_persist_independently() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.sqlite3");
        let mut settings = CompanionPreferences::load(&path).unwrap();
        assert!(!settings.quiet && !settings.paused);
        settings.quiet = true;
        settings.save(&path).unwrap();
        let mut settings = CompanionPreferences::load(&path).unwrap();
        assert!(settings.quiet && !settings.paused);
        settings.paused = true;
        settings.quiet = false;
        settings.save(&path).unwrap();
        let saved = CompanionPreferences::load(&path).unwrap();
        assert!(!saved.quiet && saved.paused);
    }
}
