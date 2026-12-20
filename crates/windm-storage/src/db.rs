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
        let mut stmt = conn.prepare("SELECT json FROM tasks ORDER BY position ASC")?;
        let rows = stmt.query_map([], |r| r.get::<_, String>(0))?;
        let mut out = Vec::new();
        for row in rows {
            let raw = row?;
            if let Ok(mut task) = serde_json::from_str::<Task>(&raw) {
                if task.status == TaskStatus::Completed {
                    task.refresh_file_presence();
                }
                out.push(task);
            }
        }
        Ok(out)
    }

    /// Persist full ordered task snapshot in a single WAL transaction.
    pub fn save_tasks_snapshot(&self, tasks: &[Task]) -> Result<(), StorageError> {
        let mut conn = self.conn.lock().map_err(|_| StorageError::LockPoisoned)?;
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM tasks", [])?;
        let now = unix_now();
        {
            let mut stmt =
                tx.prepare("INSERT INTO tasks (id, position, json, updated_at) VALUES (?1, ?2, ?3, ?4)")?;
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
}
