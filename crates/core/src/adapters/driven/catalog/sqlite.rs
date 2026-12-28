use std::path::Path;
use std::sync::Mutex;

use rusqlite::{params, Connection, Row};

use crate::domain::recording::{Recording, RecordingId};
use crate::domain::search::fold;
use crate::domain::transcript::{Line, Transcript};
use crate::ports::driven::catalog::{summarise, Catalog, Hit, Summary};
use crate::ports::driven::StorageError;

/// Raised whenever the tables change, or what can stand in them does. The file is an index, so one of another version is
/// thrown away and made again.
const SCHEMA_VERSION: i64 = 2;

const SCHEMA: &str = "
CREATE TABLE recording (
    id TEXT PRIMARY KEY, title TEXT NOT NULL, code TEXT NOT NULL, started_at INTEGER NOT NULL,
    duration INTEGER NOT NULL, bytes INTEGER NOT NULL, people TEXT NOT NULL, first_words TEXT NOT NULL
) WITHOUT ROWID;
CREATE TABLE line (
    recording TEXT NOT NULL REFERENCES recording(id) ON DELETE CASCADE, position INTEGER NOT NULL,
    start INTEGER NOT NULL, end INTEGER NOT NULL, speaker TEXT NOT NULL, is_self INTEGER NOT NULL,
    text TEXT NOT NULL, folded TEXT NOT NULL,
    PRIMARY KEY (recording, position)
) WITHOUT ROWID;
";

pub struct SqliteCatalog {
    connection: Mutex<Connection>,
}

impl SqliteCatalog {
    pub fn open(path: &Path) -> Result<Self, StorageError> {
        match Self::try_open(path) {
            Ok(catalog) => Ok(catalog),
            // Not a database, or one of another version.
            Err(_) => {
                let _ = std::fs::remove_file(path);
                Self::try_open(path)
            }
        }
    }

    fn try_open(path: &Path) -> Result<Self, StorageError> {
        let connection = Connection::open(path).map_err(sql)?;
        connection.execute_batch("PRAGMA foreign_keys = ON;").map_err(sql)?;
        let version: i64 = connection.query_row("PRAGMA user_version", [], |r| r.get(0)).map_err(sql)?;
        match version {
            SCHEMA_VERSION => {}
            0 => {
                connection.execute_batch(SCHEMA).map_err(sql)?;
                connection.execute_batch(&format!("PRAGMA user_version = {SCHEMA_VERSION}")).map_err(sql)?;
            }
            other => return Err(StorageError::Broken(format!("index of version {other}"))),
        }
        Ok(Self { connection: Mutex::new(connection) })
    }
}

fn sql(error: rusqlite::Error) -> StorageError {
    match error.sqlite_error_code() {
        Some(rusqlite::ErrorCode::DiskFull) => StorageError::Full,
        _ => StorageError::Broken(error.to_string()),
    }
}

fn id_at(row: &Row, column: usize) -> rusqlite::Result<RecordingId> {
    let text: String = row.get(column)?;
    RecordingId::parse(&text).ok_or(rusqlite::Error::InvalidQuery)
}

fn summary(row: &Row) -> rusqlite::Result<Summary> {
    let people: String = row.get(6)?;
    Ok(Summary {
        id: id_at(row, 0)?,
        title: row.get(1)?,
        code: row.get(2)?,
        started_at: row.get(3)?,
        duration: row.get(4)?,
        bytes: row.get::<_, i64>(5)? as u64,
        people: serde_json::from_str(&people).unwrap_or_default(),
        first_words: row.get(7)?,
    })
}

fn hit(row: &Row) -> rusqlite::Result<Hit> {
    let line =
        Line { start: row.get(1)?, end: row.get(2)?, speaker: row.get(3)?, is_self: row.get(4)?, text: row.get(5)? };
    Ok(Hit { id: id_at(row, 0)?, line })
}

impl Catalog for SqliteCatalog {
    fn index(&self, recording: &Recording, transcript: &Transcript) -> Result<(), StorageError> {
        let s = summarise(recording, transcript);
        let people = serde_json::to_string(&s.people).unwrap_or_default();
        let mut connection = self.connection.lock().expect("the catalog's lock");
        let change = connection.transaction().map_err(sql)?;
        change.execute("DELETE FROM recording WHERE id = ?1", [s.id.as_str()]).map_err(sql)?;
        change
            .execute(
                "INSERT INTO recording VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    s.id.as_str(),
                    s.title,
                    s.code,
                    s.started_at,
                    s.duration,
                    s.bytes as i64,
                    people,
                    s.first_words
                ],
            )
            .map_err(sql)?;
        {
            let mut insert = change.prepare("INSERT INTO line VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)").map_err(sql)?;
            for (position, l) in transcript.lines.iter().enumerate() {
                // The newline keeps a search from matching the end of a name and the start of a sentence.
                let folded = format!("{}\n{}", fold(&l.speaker), fold(&l.text));
                insert
                    .execute(params![
                        s.id.as_str(),
                        position as i64,
                        l.start,
                        l.end,
                        l.speaker,
                        l.is_self,
                        l.text,
                        folded
                    ])
                    .map_err(sql)?;
            }
        }
        change.commit().map_err(sql)
    }

    fn remove(&self, id: &RecordingId) -> Result<(), StorageError> {
        let connection = self.connection.lock().expect("the catalog's lock");
        connection.execute("DELETE FROM recording WHERE id = ?1", [id.as_str()]).map(|_| ()).map_err(sql)
    }

    fn clear(&self) -> Result<(), StorageError> {
        self.connection
            .lock()
            .expect("the catalog's lock")
            .execute("DELETE FROM recording", [])
            .map(|_| ())
            .map_err(sql)
    }

    fn list(&self) -> Result<Vec<Summary>, StorageError> {
        let connection = self.connection.lock().expect("the catalog's lock");
        let mut query = connection.prepare("SELECT * FROM recording ORDER BY id DESC").map_err(sql)?;
        let rows = query.query_map([], summary).map_err(sql)?;
        rows.collect::<Result<_, _>>().map_err(sql)
    }

    fn search(&self, text: &str) -> Result<Vec<Hit>, StorageError> {
        let wanted = fold(text.trim());
        if wanted.is_empty() {
            return Ok(Vec::new());
        }
        let connection = self.connection.lock().expect("the catalog's lock");
        let mut query = connection
            .prepare(
                "SELECT recording, start, end, speaker, is_self, text FROM line
                 WHERE instr(folded, ?1) > 0 ORDER BY recording DESC, position",
            )
            .map_err(sql)?;
        let rows = query.query_map([wanted], hit).map_err(sql)?;
        rows.collect::<Result<_, _>>().map_err(sql)
    }
}
