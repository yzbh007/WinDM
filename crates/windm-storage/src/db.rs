use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use rusqlite::{Connection, OptionalExtension, params};
use thiserror::Error;
use windm_core::{AppSettings, Task, TaskStatus};

#[derive(Debug, Error)]
pub enum StorageError {
    #[error("SQLite error: {0}")]
    Sqlite(#[from] rusqlite::Error),
    #[error("JSON serialization error: {0}")]
    Json(#[from] serde_json::Error),
    #[error("I/O error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Storage lock poisoned")]
    LockPoisoned,
}

/// Resolve `%LOCALAPPDATA%\WinDM\windm.db` dynamically without hardcoding `C:\Users`.
pub fn default_db_path() -> PathBuf {
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA")
        && !local_app_data.is_empty()
    {
        return PathBuf::from(local_app_data).join("WinDM").join("windm.db");
    }
    PathBuf::from("windm.db")
}

/// Resolve `%LOCALAPPDATA%\WinDM\torrents` for managed `.torrent` metadata cache.
pub fn default_torrents_dir() -> PathBuf {
    if let Ok(local_app_data) = std::env::var("LOCALAPPDATA")
        && !local_app_data.is_empty()
    {
        return PathBuf::from(local_app_data).join("WinDM").join("torrents");
    }
    PathBuf::from("torrents")
}

/// Persist `.torrent` bytes into the managed app-data cache so tasks remain resumable
/// even if the user deletes or moves the original `.torrent` file.
pub fn save_torrent_cache(info_hash: &str, bytes: &[u8]) -> Result<PathBuf, StorageError> {
    let dir = default_torrents_dir();
    std::fs::create_dir_all(&dir)?;
    let safe_hash: String = info_hash
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
        .collect();
    let filename = if safe_hash.is_empty() {
        let ts = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_millis())
            .unwrap_or(0);
        format!("torrent_{ts}.torrent")
    } else {
        format!("{safe_hash}.torrent")
    };
    let path = dir.join(filename);
    std::fs::write(&path, bytes)?;
    Ok(path)
}

pub struct StorageDb {
    conn: Mutex<Connection>,
}

impl StorageDb {
    pub fn open(path: &Path) -> Result<Self, StorageError> {
        if let Some(parent) = path.parent()
            && !parent.as_os_str().is_empty()
        {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        conn.pragma_update(None, "journal_mode", "WAL")?;
        conn.pragma_update(None, "synchronous", "NORMAL")?;
        conn.pragma_update(None, "temp_store", "MEMORY")?;
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS settings (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                json TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS tasks (
                id TEXT PRIMARY KEY,
                position INTEGER NOT NULL,
                json TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS tasks_quarantine (
                id TEXT PRIMARY KEY,
                raw_json TEXT NOT NULL,
                error TEXT NOT NULL,
                quarantined_at INTEGER NOT NULL
            );
            CREATE INDEX IF NOT EXISTS idx_tasks_position ON tasks(position);
            ",
        )?;
        Ok(Self { conn: Mutex::new(conn) })
    }

    pub fn open_in_memory() -> Result<Self, StorageError> {
        let conn = Connection::open_in_memory()?;
        conn.execute_batch(
            "
            CREATE TABLE IF NOT EXISTS settings (
                id INTEGER PRIMARY KEY CHECK (id = 1),
                json TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS tasks (
                id TEXT PRIMARY KEY,
                position INTEGER NOT NULL,
                json TEXT NOT NULL,
                updated_at INTEGER NOT NULL
            );
            CREATE TABLE IF NOT EXISTS tasks_quarantine (
                id TEXT PRIMARY KEY,
                raw_json TEXT NOT NULL,
                error TEXT NOT NULL,
                quarantined_at INTEGER NOT NULL
            );
            ",
        )?;
        Ok(Self { conn: Mutex::new(conn) })
    }

    pub fn load_settings(&self) -> Result<Option<AppSettings>, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let raw: Option<String> = conn
            .query_row("SELECT json FROM settings WHERE id = 1", [], |r| r.get(0))
            .optional()?;
        match raw {
            Some(s) => Ok(Some(serde_json::from_str(&s)?)),
            None => Ok(None),
        }
    }

    pub fn save_settings(&self, settings: &AppSettings) -> Result<(), StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let json = serde_json::to_string(settings)?;
        let now = unix_now();
        conn.execute(
            "INSERT INTO settings (id, json, updated_at) VALUES (1, ?1, ?2)
             ON CONFLICT(id) DO UPDATE SET json = excluded.json, updated_at = excluded.updated_at",
            params![json, now],
        )?;
        Ok(())
    }

    pub fn load_tasks(&self) -> Result<Vec<Task>, StorageError> {
        let conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let mut stmt = conn.prepare("SELECT id, json FROM tasks ORDER BY position ASC")?;
        let rows = stmt.query_map([], |r| Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?)))?;
        let mut out = Vec::new();
        let mut bad_rows: Vec<(String, String, String)> = Vec::new();
        for row in rows {
            let (id, raw) = row?;
            match serde_json::from_str::<Task>(&raw) {
                Ok(mut task) => {
                    if task.status == TaskStatus::Completed {
                        task.refresh_file_presence();
                    }
                    out.push(task);
                }
                Err(e) => {
                    bad_rows.push((id, raw, e.to_string()));
                }
            }
        }
        drop(stmt);
        // Preserve unparseable rows in `tasks_quarantine` instead of silently dropping them (L-06)
        if !bad_rows.is_empty() {
            let now = unix_now();
            for (id, raw, err) in bad_rows {
                let _ = conn.execute(
                    "INSERT INTO tasks_quarantine (id, raw_json, error, quarantined_at) VALUES (?1, ?2, ?3, ?4)
                     ON CONFLICT(id) DO UPDATE SET raw_json = excluded.raw_json, error = excluded.error, quarantined_at = excluded.quarantined_at",
                    params![id, raw, err, now],
                );
            }
        }
        Ok(out)
    }

    /// Persist full ordered task snapshot in a single WAL transaction using UPSERT
    /// plus targeted deletion of removed task IDs (no full-table DELETE).
    pub fn save_tasks_snapshot(&self, tasks: &[Task]) -> Result<(), StorageError> {
        let mut conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let tx = conn.transaction()?;
        let now = unix_now();
        let live_ids: std::collections::HashSet<&str> = tasks.iter().map(|t| t.id.as_str()).collect();
        let existing_ids: Vec<String> = {
            let mut stmt = tx.prepare("SELECT id FROM tasks")?;
            let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
            rows.filter_map(Result::ok).collect()
        };
        {
            let mut del_stmt = tx.prepare("DELETE FROM tasks WHERE id = ?1")?;
            for id in &existing_ids {
                if !live_ids.contains(id.as_str()) {
                    del_stmt.execute(params![id])?;
                }
            }
        }
        {
            let mut stmt = tx.prepare(
                "INSERT INTO tasks (id, position, json, updated_at) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(id) DO UPDATE SET position = excluded.position, json = excluded.json, updated_at = excluded.updated_at",
            )?;
            for (pos, task) in tasks.iter().enumerate() {
                // Avoid storing transient high-frequency connection rows in SQLite
                let mut persisted = task.clone();
                persisted.connections.clear();
                let json = serde_json::to_string(&persisted)?;
                stmt.execute(params![task.id, pos as i64, json, now])?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}

fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use windm_core::{Language, Protocol};

    #[test]
    fn sqlite_settings_and_tasks_roundtrip() {
        let db = StorageDb::open_in_memory().unwrap();
        let settings = AppSettings::with_defaults("C:\\Downloads".into(), Language::ZhCn);
        db.save_settings(&settings).unwrap();
        let loaded_s = db.load_settings().unwrap().unwrap();
        assert_eq!(loaded_s.max_down_tasks, 3);
        assert_eq!(loaded_s.default_threads, 8);

        let t = Task::new_queued_from_url(
            "t_test".into(),
            "https://example.com/file.bin",
            "C:\\Downloads",
            &settings,
            false,
            String::new(),
            String::new(),
        );
        db.save_tasks_snapshot(&[t]).unwrap();
        let loaded_t = db.load_tasks().unwrap();
        assert_eq!(loaded_t.len(), 1);
        assert_eq!(loaded_t[0].proto, Protocol::Http);
        assert_eq!(loaded_t[0].name, "file.bin");
    }

    #[test]
    fn unparseable_task_is_quarantined_and_upsert_preserves_valid() {
        let db = StorageDb::open_in_memory().unwrap();
        let settings = AppSettings::with_defaults("C:\\Downloads".into(), Language::ZhCn);
        {
            let conn = db.conn.lock().unwrap();
            conn.execute(
                "INSERT INTO tasks (id, position, json, updated_at) VALUES (?1, 0, ?2, 0)",
                params!["corrupt_1", "{not valid json"],
            )
            .unwrap();
        }
        let loaded = db.load_tasks().unwrap();
        assert!(loaded.is_empty());
        let quarantined: i64 = db
            .conn
            .lock()
            .unwrap()
            .query_row(
                "SELECT COUNT(*) FROM tasks_quarantine WHERE id = 'corrupt_1'",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(quarantined, 1);

        // Save one valid task via UPSERT and remove nothing else
        let t = Task::new_queued_from_url(
            "t_good".into(),
            "https://example.com/a.bin",
            "C:\\Downloads",
            &settings,
            false,
            String::new(),
            String::new(),
        );
        db.save_tasks_snapshot(&[t]).unwrap();
        let after = db.load_tasks().unwrap();
        assert_eq!(after.len(), 1);
        assert_eq!(after[0].id, "t_good");
    }
}
