use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

const MIGRATIONS_TABLE: &str = "_migrations";
const ERROR_TABLE: &str = "application_errors";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Schema {
    Migrated(u32),
    NotMigrated,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ErrorLog {
    Count(i64),
    TableMissing,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Report {
    pub database: PathBuf,
    pub tables: i64,
    pub schema: Schema,
    pub errors: ErrorLog,
}

impl Report {
    #[must_use]
    pub fn lines(&self) -> Vec<String> {
        let migrated = matches!(self.schema, Schema::Migrated(_));
        let mut lines = vec![if migrated {
            "healthcheck: OK".to_string()
        } else {
            "healthcheck: OK (schema not migrated)".to_string()
        }];
        lines.push(format!("  database:   {}", self.database.display()));
        lines.push(format!("  tables:     {}", self.tables));
        lines.push(match self.schema {
            Schema::Migrated(version) => format!("  schema:     version {version}"),
            Schema::NotMigrated => format!(
                "  schema:     not migrated (no {MIGRATIONS_TABLE} table); \
                 `cargo xtask migrate --db {}` creates it",
                self.database.display()
            ),
        });
        lines.push(match self.errors {
            ErrorLog::Count(count) => format!("  errors:     {count} (in {ERROR_TABLE})"),
            ErrorLog::TableMissing => {
                format!("  errors:     not available (no {ERROR_TABLE} table)")
            }
        });
        lines
    }
}

pub fn run(db_path: &Path) -> Result<Report> {
    if !db_path.exists() {
        bail!("database file not found: {}", db_path.display());
    }
    let conn = spp_core::db::open(db_path).context("open database")?;
    let tables: i64 = conn.query_row(
        "SELECT COUNT(*) FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%'",
        [],
        |row| row.get(0),
    )?;
    let schema = if table_exists(&conn, MIGRATIONS_TABLE)? {
        Schema::Migrated(spp_core::db::latest_version(&conn)?)
    } else {
        Schema::NotMigrated
    };
    let errors = if table_exists(&conn, ERROR_TABLE)? {
        ErrorLog::Count(count_rows(&conn)?)
    } else {
        ErrorLog::TableMissing
    };
    Ok(Report {
        database: db_path.to_path_buf(),
        tables,
        schema,
        errors,
    })
}

fn table_exists(conn: &rusqlite::Connection, name: &str) -> Result<bool> {
    let exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name=?1)",
        [name],
        |row| row.get(0),
    )?;
    Ok(exists)
}

fn count_rows(conn: &rusqlite::Connection) -> Result<i64> {
    let count: i64 = conn.query_row(&format!("SELECT COUNT(*) FROM {ERROR_TABLE}"), [], |row| {
        row.get(0)
    })?;
    Ok(count)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Scratch(PathBuf);

    impl Scratch {
        fn new(tag: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "spp-healthcheck-test-{tag}-{}-{}.db",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .expect("clock")
                    .as_nanos()
            ));
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_file(&self.0);
            for suffix in ["-wal", "-shm"] {
                let mut sibling = self.0.clone().into_os_string();
                sibling.push(suffix);
                let _ = std::fs::remove_file(Path::new(&sibling));
            }
        }
    }

    #[test]
    fn an_empty_database_is_reported_as_not_migrated() {
        let file = Scratch::new("empty");
        std::fs::write(&file.0, b"").expect("empty database file");

        let report = run(&file.0).expect("healthcheck");

        assert_eq!(report.schema, Schema::NotMigrated);
        assert_eq!(report.errors, ErrorLog::TableMissing);
        assert_eq!(report.tables, 0);
        let text = report.lines().join("\n");
        assert!(text.contains("schema not migrated"), "{text}");
        assert!(text.contains("cargo xtask migrate --db"), "{text}");
        assert!(text.contains("no application_errors table"), "{text}");
    }

    #[test]
    fn a_missing_database_is_an_error_and_is_not_created() {
        let file = Scratch::new("missing");

        let err = run(&file.0).expect_err("a missing database is not healthy");

        assert!(err.to_string().contains("database file not found"), "{err}");
        assert!(!file.0.exists());
    }

    #[test]
    fn a_migrated_database_reports_its_version_and_error_count() {
        let file = Scratch::new("migrated");
        let mut conn = spp_core::db::open(&file.0).expect("open");
        spp_core::bootstrap::apply_all(&mut conn).expect("migrate");
        conn.execute(
            "INSERT INTO application_errors (service, message, level)
             VALUES ('healthcheck-test', 'one recorded error', 'error')",
            [],
        )
        .expect("record an error");
        drop(conn);

        let report = run(&file.0).expect("healthcheck");

        assert!(
            matches!(report.schema, Schema::Migrated(version) if version > 0),
            "{:?}",
            report.schema
        );
        assert_eq!(report.errors, ErrorLog::Count(1));
        assert!(report.tables > 0);
        let text = report.lines().join("\n");
        assert!(text.starts_with("healthcheck: OK\n"), "{text}");
        assert!(
            text.contains("errors:     1 (in application_errors)"),
            "{text}"
        );
    }

    #[test]
    fn an_older_schema_without_the_error_table_is_still_reported() {
        let file = Scratch::new("old-schema");
        let conn = spp_core::db::open(&file.0).expect("open");
        conn.execute_batch(
            "CREATE TABLE _migrations (
                version INTEGER PRIMARY KEY,
                applied_at TEXT NOT NULL,
                label TEXT
            );
            INSERT INTO _migrations (version, applied_at, label)
            VALUES (3, '2026-01-01T00:00:00.000Z', 'early schema');",
        )
        .expect("old schema");
        drop(conn);

        let report = run(&file.0).expect("healthcheck");

        assert_eq!(report.schema, Schema::Migrated(3));
        assert_eq!(report.errors, ErrorLog::TableMissing);
    }
}
