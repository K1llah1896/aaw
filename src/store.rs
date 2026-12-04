//! Local session store backed by SQLite.
//!
//! Sessions never leave this machine. The store is best-effort: opening or
//! writing can fail, and the caller is expected to log the failure and keep
//! training rather than stop.

use std::path::Path;

use rusqlite::{params, Connection};

use crate::session::SessionResult;

/// Version of the table layout this build writes.
///
/// Version 2 added `sensitivity_scale` and version 3 added `monitor_dpi`. A
/// database written by an older build is migrated in place when it is opened; a
/// newer one is left untouched.
pub const SCHEMA_VERSION: i64 = 3;

/// The column the version-1 layout lacks.
const SCALE_COLUMN: &str = "sensitivity_scale";

/// The column the version-2 layout lacks. Nullable because a row written on a
/// build that did not record it cannot be given a truthful value afterwards.
const DPI_COLUMN: &str = "monitor_dpi";

/// The version-1 table, kept so the migration can be tested against the real
/// layout instead of a paraphrase of it.
#[cfg(test)]
const VERSION_1_SCHEMA: &str = "CREATE TABLE sessions (
     id INTEGER PRIMARY KEY AUTOINCREMENT,
     schema_version INTEGER NOT NULL,
     mode TEXT NOT NULL,
     started_at_ms INTEGER NOT NULL,
     duration_ms INTEGER NOT NULL,
     hits INTEGER NOT NULL,
     misses INTEGER NOT NULL,
     accuracy REAL,
     mean_reaction_ms INTEGER
 );";

/// What recording a finished session did.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stored {
    /// The row was written; carries its row id.
    Inserted(i64),
    /// The session had no hits and no misses, so nothing was written.
    Skipped,
}

/// A finished session plus the wall-clock time it started.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SessionRecord {
    pub result: SessionResult,
    /// Unix milliseconds when the session started.
    pub started_at_ms: u64,
    /// DPI of the monitor the session was trained on, or `None` when the
    /// caller did not know it.
    pub monitor_dpi: Option<u32>,
}

/// An open session database.
pub struct Store {
    connection: Connection,
}

impl Store {
    /// Open (creating if needed) the database at `path`.
    pub fn open(path: &Path) -> Result<Self, String> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent).map_err(|error| {
                format!(
                    "storage_unavailable path={} error={error}",
                    parent.display()
                )
            })?;
        }
        let connection = Connection::open(path).map_err(|error| {
            format!("database_unavailable path={} error={error}", path.display())
        })?;
        Self::prepare(connection)
    }

    /// Open an empty database in memory, for tests and probes.
    pub fn in_memory() -> Result<Self, String> {
        let connection = Connection::open_in_memory()
            .map_err(|error| format!("database_unavailable {error}"))?;
        Self::prepare(connection)
    }

    fn prepare(connection: Connection) -> Result<Self, String> {
        let found = user_version(&connection)?;
        if found > SCHEMA_VERSION {
            // Write nothing: a newer build owns this file's layout.
            return Err(format!(
                "store_version_unsupported found={found} supported={SCHEMA_VERSION}"
            ));
        }
        if let Err(error) = connection.execute_batch(&format!(
            "CREATE TABLE IF NOT EXISTS sessions (
                 id INTEGER PRIMARY KEY AUTOINCREMENT,
                 schema_version INTEGER NOT NULL,
                 mode TEXT NOT NULL,
                 started_at_ms INTEGER NOT NULL,
                 duration_ms INTEGER NOT NULL,
                 hits INTEGER NOT NULL,
                 misses INTEGER NOT NULL,
                 accuracy REAL,
                 mean_reaction_ms INTEGER,
                 {SCALE_COLUMN} REAL,
                 {DPI_COLUMN} INTEGER
             );"
        )) {
            return Err(format!("database_unavailable error={error}"));
        }
        // `CREATE TABLE IF NOT EXISTS` leaves a version-1 table alone, so the
        // added column needs its own step. Checking the columns rather than only
        // the version also repairs a file whose version was already bumped.
        for (column, kind) in [(SCALE_COLUMN, "REAL"), (DPI_COLUMN, "INTEGER")] {
            if !has_column(&connection, "sessions", column)? {
                if let Err(error) = connection
                    .execute_batch(&format!("ALTER TABLE sessions ADD COLUMN {column} {kind};"))
                {
                    return Err(format!("database_unavailable error={error}"));
                }
            }
        }
        if found < SCHEMA_VERSION {
            if let Err(error) = connection.pragma_update(None, "user_version", SCHEMA_VERSION) {
                return Err(format!("database_unavailable error={error}"));
            }
        }
        Ok(Self { connection })
    }

    /// Write one finished session. Empty sessions are skipped by design.
    pub fn record(&self, record: &SessionRecord) -> Result<Stored, String> {
        if record.result.is_empty() {
            return Ok(Stored::Skipped);
        }
        let result = record.result;
        self.connection
            .execute(
                "INSERT INTO sessions (
                     schema_version, mode, started_at_ms, duration_ms,
                     hits, misses, accuracy, mean_reaction_ms, sensitivity_scale,
                     monitor_dpi
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
                params![
                    SCHEMA_VERSION,
                    result.mode,
                    record.started_at_ms as i64,
                    result.duration_ms as i64,
                    result.hits as i64,
                    result.misses as i64,
                    result.accuracy.map(f64::from),
                    result.mean_reaction_ms.map(|ms| ms as i64),
                    result.pixels_per_degree,
                    record.monitor_dpi.map(i64::from),
                ],
            )
            .map(|_| Stored::Inserted(self.connection.last_insert_rowid()))
            .map_err(|error| format!("session_store_failed error={error}"))
    }

    /// Read every stored session, oldest first.
    pub fn read_all(&self) -> Result<Vec<StoredSession>, String> {
        let mut statement = self
            .connection
            .prepare(
                "SELECT schema_version, mode, started_at_ms, duration_ms,
                        hits, misses, accuracy, mean_reaction_ms, sensitivity_scale,
                        monitor_dpi
                 FROM sessions ORDER BY id",
            )
            .map_err(|error| format!("session_read_failed error={error}"))?;
        let rows = statement
            .query_map([], |row| {
                Ok(StoredSession {
                    schema_version: row.get(0)?,
                    mode: row.get(1)?,
                    started_at_ms: row.get::<_, i64>(2)? as u64,
                    duration_ms: row.get::<_, i64>(3)? as u64,
                    hits: row.get::<_, i64>(4)? as u64,
                    misses: row.get::<_, i64>(5)? as u64,
                    accuracy: row.get(6)?,
                    mean_reaction_ms: row.get::<_, Option<i64>>(7)?.map(|ms| ms as u64),
                    sensitivity_scale: row.get(8)?,
                    monitor_dpi: row.get::<_, Option<i64>>(9)?.map(|dpi| dpi as u32),
                })
            })
            .map_err(|error| format!("session_read_failed error={error}"))?;
        rows.collect::<Result<Vec<_>, _>>()
            .map_err(|error| format!("session_read_failed error={error}"))
    }
}

/// One row read back from the store.
#[derive(Clone, Debug, PartialEq)]
pub struct StoredSession {
    pub schema_version: i64,
    pub mode: String,
    pub started_at_ms: u64,
    pub duration_ms: u64,
    pub hits: u64,
    pub misses: u64,
    pub accuracy: Option<f64>,
    pub mean_reaction_ms: Option<u64>,
    /// The session's scale; `None` for a row written before version 2, whose
    /// geometry is unknown and therefore not comparable.
    pub sensitivity_scale: Option<f64>,
    /// The monitor DPI the session was trained on; `None` for a row written
    /// before version 3.
    pub monitor_dpi: Option<u32>,
}

/// The `user_version` of an open database.
fn user_version(connection: &Connection) -> Result<i64, String> {
    connection
        .query_row("PRAGMA user_version", [], |row| row.get(0))
        .map_err(|error| format!("database_unavailable error={error}"))
}

/// Whether a table already has a column.
fn has_column(connection: &Connection, table: &str, column: &str) -> Result<bool, String> {
    let mut statement = connection
        .prepare(&format!("PRAGMA table_info({table})"))
        .map_err(|error| format!("database_unavailable error={error}"))?;
    let names = statement
        .query_map([], |row| row.get::<_, String>(1))
        .map_err(|error| format!("database_unavailable error={error}"))?;
    for name in names {
        if name.map_err(|error| format!("database_unavailable error={error}"))? == column {
            return Ok(true);
        }
    }
    Ok(false)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn result(hits: u64, misses: u64) -> SessionResult {
        SessionResult {
            mode: "classic",
            hits,
            misses,
            accuracy: if hits + misses == 0 {
                None
            } else {
                Some(hits as f32 / (hits + misses) as f32)
            },
            mean_reaction_ms: if hits == 0 { None } else { Some(412) },
            duration_ms: 12_500,
            pixels_per_degree: crate::sensitivity::DEFAULT_PIXELS_PER_DEGREE,
            scale_limited: false,
        }
    }

    fn record(hits: u64, misses: u64) -> SessionRecord {
        SessionRecord {
            result: result(hits, misses),
            started_at_ms: 1_700_000_000_000,
            monitor_dpi: Some(144),
        }
    }

    #[test]
    fn a_written_session_reads_back_with_every_column() {
        let store = Store::in_memory().expect("in-memory store opens");
        let stored = store.record(&record(7, 3)).expect("write succeeds");
        assert!(matches!(stored, Stored::Inserted(1)));
        let rows = store.read_all().expect("read succeeds");
        assert_eq!(rows.len(), 1);
        let row = &rows[0];
        assert_eq!(row.schema_version, SCHEMA_VERSION);
        assert_eq!(row.mode, "classic");
        assert_eq!(row.started_at_ms, 1_700_000_000_000);
        assert_eq!(row.duration_ms, 12_500);
        assert_eq!((row.hits, row.misses), (7, 3));
        // f32 in, f64 out: compare within one f32 step.
        let accuracy = row.accuracy.expect("stored accuracy is present");
        assert!((accuracy - 0.7).abs() < 1e-6, "got {accuracy}");
        assert_eq!(row.mean_reaction_ms, Some(412));
        assert_eq!(
            row.sensitivity_scale,
            Some(crate::sensitivity::DEFAULT_PIXELS_PER_DEGREE)
        );
        assert_eq!(row.monitor_dpi, Some(144));
    }

    #[test]
    fn a_row_from_a_build_that_did_not_record_the_dpi_reads_back_without_one() {
        let store = Store::in_memory().expect("in-memory store opens");
        let mut unnamed = record(2, 1);
        unnamed.monitor_dpi = None;
        store.record(&unnamed).expect("write succeeds");
        let rows = store.read_all().expect("read succeeds");
        assert_eq!(rows[0].monitor_dpi, None, "an unknown DPI stays unknown");
    }

    #[test]
    fn a_session_without_a_profile_stores_the_default_scale() {
        let store = Store::in_memory().expect("in-memory store opens");
        store.record(&record(1, 0)).expect("write succeeds");
        let rows = store.read_all().expect("read succeeds");
        assert_eq!(
            rows[0].sensitivity_scale,
            Some(crate::sensitivity::DEFAULT_PIXELS_PER_DEGREE)
        );
    }

    #[test]
    fn a_stored_row_carries_the_session_scale() {
        let store = Store::in_memory().expect("in-memory store opens");
        let mut finished = record(2, 1);
        finished.result.pixels_per_degree = 45.454_545;
        finished.result.scale_limited = true;
        store.record(&finished).expect("write succeeds");
        let rows = store.read_all().expect("read succeeds");
        let scale = rows[0].sensitivity_scale.expect("the scale is stored");
        assert!((scale - 45.454_545).abs() < 1e-6);
    }

    fn temp_database(tag: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("aim-anywhere-store-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        dir.join("sessions.db")
    }

    /// Build a database exactly as version 1 left it: the old table, the old
    /// `user_version`, and one stored session with no scale.
    fn write_version_1_database(path: &Path) {
        let connection = Connection::open(path).expect("version-1 database opens");
        connection
            .execute_batch(VERSION_1_SCHEMA)
            .expect("version-1 schema applies");
        connection
            .pragma_update(None, "user_version", 1)
            .expect("version is set");
        connection
            .execute(
                "INSERT INTO sessions (
                     schema_version, mode, started_at_ms, duration_ms,
                     hits, misses, accuracy, mean_reaction_ms
                 ) VALUES (1, 'classic', 1700000000000, 12500, 7, 3, 0.7, 412)",
                [],
            )
            .expect("version-1 row writes");
    }

    #[test]
    fn a_version_1_database_is_migrated_and_keeps_its_rows() {
        let path = temp_database("migrate");
        write_version_1_database(&path);

        let store = Store::open(&path).expect("the old database migrates");
        let rows = store.read_all().expect("read succeeds");
        assert_eq!(rows.len(), 1, "no data is lost by the migration");
        assert_eq!(rows[0].schema_version, 1, "the row keeps its own version");
        assert_eq!((rows[0].hits, rows[0].misses), (7, 3));
        assert_eq!(rows[0].mean_reaction_ms, Some(412));
        assert_eq!(
            rows[0].sensitivity_scale, None,
            "a row written before the scale existed has no scale"
        );

        // The migration also moves the file forward and adds the column.
        let connection = Connection::open(&path).expect("reopen");
        assert_eq!(
            user_version(&connection).expect("version readable"),
            SCHEMA_VERSION
        );
        assert!(has_column(&connection, "sessions", SCALE_COLUMN).expect("columns readable"));
        drop(connection);
        drop(store);

        // A second open is a no-op rather than a second migration.
        let reopened = Store::open(&path).expect("the migrated database reopens");
        assert_eq!(reopened.read_all().expect("read succeeds").len(), 1);
        let _ = std::fs::remove_dir_all(path.parent().expect("parent exists"));
    }

    #[test]
    fn a_version_1_database_accepts_new_rows_after_migration() {
        let path = temp_database("migrate-write");
        write_version_1_database(&path);
        let store = Store::open(&path).expect("the old database migrates");
        let mut finished = record(1, 0);
        finished.result.pixels_per_degree = 45.454_545;
        assert_eq!(
            store.record(&finished).expect("write succeeds"),
            Stored::Inserted(2)
        );
        let rows = store.read_all().expect("read succeeds");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].schema_version, SCHEMA_VERSION);
        assert!(
            (rows[1].sensitivity_scale.expect("new row has a scale") - 45.454_545).abs() < 1e-6
        );
        drop(store);
        let _ = std::fs::remove_dir_all(path.parent().expect("parent exists"));
    }

    /// Build a database exactly as version 2 left it: the scale column, the old
    /// `user_version`, and one stored session with no DPI.
    fn write_version_2_database(path: &Path) {
        let connection = Connection::open(path).expect("version-2 database opens");
        connection
            .execute_batch(&format!(
                "CREATE TABLE sessions (
                     id INTEGER PRIMARY KEY AUTOINCREMENT,
                     schema_version INTEGER NOT NULL,
                     mode TEXT NOT NULL,
                     started_at_ms INTEGER NOT NULL,
                     duration_ms INTEGER NOT NULL,
                     hits INTEGER NOT NULL,
                     misses INTEGER NOT NULL,
                     accuracy REAL,
                     mean_reaction_ms INTEGER,
                     {SCALE_COLUMN} REAL
                 );"
            ))
            .expect("version-2 schema applies");
        connection
            .pragma_update(None, "user_version", 2)
            .expect("version is set");
        connection
            .execute(
                "INSERT INTO sessions (
                     schema_version, mode, started_at_ms, duration_ms,
                     hits, misses, accuracy, mean_reaction_ms, sensitivity_scale
                 ) VALUES (2, 'classic', 1700000000000, 12500, 7, 3, 0.7, 412, 70.0)",
                [],
            )
            .expect("version-2 row writes");
    }

    #[test]
    fn a_version_2_database_gains_the_dpi_column_without_losing_rows() {
        let path = temp_database("migrate-v2");
        write_version_2_database(&path);

        let store = Store::open(&path).expect("the version-2 database migrates");
        let rows = store.read_all().expect("read succeeds");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].schema_version, 2, "the row keeps its own version");
        assert_eq!(rows[0].sensitivity_scale, Some(70.0));
        assert_eq!(
            rows[0].monitor_dpi, None,
            "a row written before the DPI existed has no DPI"
        );

        let connection = Connection::open(&path).expect("reopen");
        assert_eq!(
            user_version(&connection).expect("version readable"),
            SCHEMA_VERSION
        );
        assert!(has_column(&connection, "sessions", DPI_COLUMN).expect("columns readable"));
        drop(connection);
        drop(store);

        // New rows on the migrated file do carry the DPI.
        let store = Store::open(&path).expect("the migrated database reopens");
        store.record(&record(1, 0)).expect("write succeeds");
        let rows = store.read_all().expect("read succeeds");
        assert_eq!(rows[1].schema_version, SCHEMA_VERSION);
        assert_eq!(rows[1].monitor_dpi, Some(144));
        drop(store);
        let _ = std::fs::remove_dir_all(path.parent().expect("parent exists"));
    }

    #[test]
    fn a_newer_database_is_reported_and_left_untouched() {
        let path = temp_database("future");
        // Write the current layout, then simulate a newer build by moving the
        // version past what this build supports.
        let store = Store::open(&path).expect("store opens");
        store.record(&record(1, 0)).expect("write succeeds");
        drop(store);
        let connection = Connection::open(&path).expect("reopen");
        connection
            .pragma_update(None, "user_version", 99)
            .expect("version is set");
        drop(connection);

        let error = Store::open(&path).err().expect("the newer file is refused");
        assert_eq!(
            error, "store_version_unsupported found=99 supported=3",
            "the error names both versions"
        );

        let connection = Connection::open(&path).expect("reopen");
        assert_eq!(user_version(&connection).expect("version readable"), 99);
        assert_eq!(
            connection
                .query_row("SELECT COUNT(*) FROM sessions", [], |row| row
                    .get::<_, i64>(0))
                .expect("rows still readable"),
            1,
            "the refused file was not written to"
        );
        drop(connection);
        let _ = std::fs::remove_dir_all(path.parent().expect("parent exists"));
    }

    #[test]
    fn an_empty_session_is_not_stored() {
        let store = Store::in_memory().expect("in-memory store opens");
        assert_eq!(
            store.record(&record(0, 0)).expect("write succeeds"),
            Stored::Skipped
        );
        assert!(store.read_all().expect("read succeeds").is_empty());
    }

    #[test]
    fn a_session_without_hits_still_stores_its_misses() {
        let store = Store::in_memory().expect("in-memory store opens");
        store.record(&record(0, 5)).expect("write succeeds");
        let rows = store.read_all().expect("read succeeds");
        assert_eq!(rows.len(), 1);
        assert_eq!((rows[0].hits, rows[0].misses), (0, 5));
        assert_eq!(rows[0].accuracy, Some(0.0));
        assert_eq!(rows[0].mean_reaction_ms, None);
    }

    #[test]
    fn a_file_backed_store_writes_and_reads_on_disk() {
        let dir = std::env::temp_dir().join(format!("aim-anywhere-store-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("nested").join("sessions.db");
        let store = Store::open(&path).expect("store opens");
        store.record(&record(1, 0)).expect("write succeeds");
        drop(store);
        let reopened = Store::open(&path).expect("store reopens");
        assert_eq!(reopened.read_all().expect("read succeeds").len(), 1);
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn an_unusable_path_reports_a_diagnosable_failure_and_the_session_survives() {
        let dir =
            std::env::temp_dir().join(format!("aim-anywhere-store-broken-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create temp dir");
        // A regular file where the parent directory should be.
        let blocker = dir.join("blocked");
        std::fs::write(&blocker, b"not a directory").expect("write blocker");

        let error = Store::open(&blocker.join("sessions.db"))
            .err()
            .expect("open fails");
        assert!(error.starts_with("storage_unavailable "), "got {error}");

        // The session itself is unaffected: a finished session is still a
        // finished session even when it cannot be written.
        let finished = result(4, 1);
        assert!(!finished.is_empty());
        assert_eq!(finished.hits, 4);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
