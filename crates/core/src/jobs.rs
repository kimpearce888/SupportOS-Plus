use rusqlite::{Connection, params};

use crate::error::{Error, Result};
use crate::textutil::cap_chars;

pub(crate) fn ensure_jobs_table(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "CREATE TABLE IF NOT EXISTS jobs (
            id            INTEGER PRIMARY KEY AUTOINCREMENT,
            queue         TEXT    NOT NULL,
            type          TEXT    NOT NULL,
            priority      INTEGER NOT NULL DEFAULT 2,
            status        TEXT    NOT NULL DEFAULT 'queued',
            payload       TEXT,
            attempt       INTEGER DEFAULT 0,
            max_attempts  INTEGER DEFAULT 3,
            error         TEXT,
            result        TEXT,
            run_at        TEXT,
            locked_by     TEXT,
            locked_at     TEXT,
            created_at    TEXT    NOT NULL DEFAULT (datetime('now')),
            started_at    TEXT,
            completed_at  TEXT
        );
        CREATE INDEX IF NOT EXISTS idx_jobs_status
            ON jobs (status, priority, run_at);
        CREATE INDEX IF NOT EXISTS idx_jobs_queue
            ON jobs (queue, status);",
    )?;
    let has_result: bool = conn
        .query_row(
            "SELECT COUNT(*) > 0 FROM pragma_table_info('jobs') WHERE name = 'result'",
            [],
            |r| r.get(0),
        )
        .unwrap_or(false);
    if !has_result {
        conn.execute("ALTER TABLE jobs ADD COLUMN result TEXT", [])?;
    }
    Ok(())
}

pub fn enqueue(conn: &Connection, kind: &str, payload: &str) -> Result<i64> {
    enqueue_on(conn, "sync", kind, payload, 2, 3)
}

pub fn enqueue_on(
    conn: &Connection,
    queue: &str,
    kind: &str,
    payload: &str,
    priority: i64,
    max_attempts: i64,
) -> Result<i64> {
    ensure_jobs_table(conn)?;
    conn.execute(
        "INSERT INTO jobs (queue, type, priority, payload, max_attempts, run_at)
         VALUES (?1, ?2, ?3, ?4, ?5, datetime('now'))",
        params![queue, kind, priority, payload, max_attempts],
    )?;
    Ok(conn.last_insert_rowid())
}

pub fn has_pending(conn: &Connection, queue: &str, kind: &str) -> Result<bool> {
    ensure_jobs_table(conn)?;
    let pending: i64 = conn.query_row(
        "SELECT COUNT(*) FROM jobs WHERE queue = ?1 AND type = ?2 AND status = 'queued'",
        params![queue, kind],
        |r| r.get(0),
    )?;
    Ok(pending > 0)
}

pub(crate) fn claim_next(conn: &mut Connection, queue: Option<&str>) -> Result<Option<ClaimedJob>> {
    let tx = conn.transaction()?;
    type ClaimRow = (i64, String, String, i64);
    let select_row = |stmt: &mut rusqlite::Statement<'_>,
                      params: &[&dyn rusqlite::ToSql]|
     -> rusqlite::Result<Option<ClaimRow>> {
        let mut rows = stmt.query(params)?;
        match rows.next()? {
            Some(r) => Ok(Some((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))),
            None => Ok(None),
        }
    };
    let row: Option<ClaimRow> = match queue {
        Some(q) => {
            let mut stmt = tx.prepare(
                "SELECT id, type, payload, attempt
                   FROM jobs
                  WHERE status = 'queued'
                    AND (run_at IS NULL OR run_at <= datetime('now'))
                    AND queue = ?
                  ORDER BY priority ASC, id ASC
                  LIMIT 1;",
            )?;
            select_row(&mut stmt, &[&q])?
        }
        None => {
            let mut stmt = tx.prepare(
                "SELECT id, type, payload, attempt
                   FROM jobs
                  WHERE status = 'queued'
                    AND (run_at IS NULL OR run_at <= datetime('now'))
                  ORDER BY priority ASC, id ASC
                  LIMIT 1;",
            )?;
            select_row(&mut stmt, &[])?
        }
    };

    let Some((id, kind, payload, attempt)) = row else {
        return Ok(None);
    };

    let claimed = tx.execute(
        "UPDATE jobs
            SET status = 'running',
                started_at = datetime('now'),
                attempt = ?1
          WHERE id = ?2 AND status = 'queued'",
        params![attempt + 1, id],
    )?;
    tx.commit()?;

    if claimed == 0 {
        return Ok(None);
    }

    Ok(Some(ClaimedJob { id, kind, payload }))
}

#[derive(Debug, Clone)]
pub(crate) struct ClaimedJob {
    pub id: i64,
    pub kind: String,
    pub payload: String,
}

pub fn complete(conn: &Connection, id: i64) -> Result<()> {
    let rows = conn.execute(
        "UPDATE jobs SET status = 'completed', completed_at = datetime('now'), error = NULL
          WHERE id = ?1 AND status = 'running'",
        params![id],
    )?;
    if rows == 0 {
        return Err(Error::Other(
            format!("job {id} not in 'running' state; cannot complete").into(),
        ));
    }
    Ok(())
}

pub(crate) fn complete_with_result(conn: &Connection, id: i64, result: &str) -> Result<()> {
    let rows = conn.execute(
        "UPDATE jobs SET status = 'completed', completed_at = datetime('now'), error = NULL,
                         result = ?2
          WHERE id = ?1 AND status = 'running'",
        params![id, result],
    )?;
    if rows == 0 {
        return Err(Error::Other(
            format!("job {id} not in 'running' state; cannot complete").into(),
        ));
    }
    Ok(())
}

pub fn fail(conn: &Connection, id: i64, error: &str, retryable: bool) -> Result<()> {
    let row: Option<(i64, i64)> = conn
        .prepare("SELECT attempt, max_attempts FROM jobs WHERE id = ?1 AND status = 'running'")?
        .query_row(params![id], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
        })
        .ok();

    let Some((attempt, max_attempts)) = row else {
        return Err(Error::Other(
            format!("job {id} not in 'running' state; cannot fail").into(),
        ));
    };

    let error: String = cap_chars(error, 1000);
    let can_retry = retryable && attempt < max_attempts;
    if !can_retry {
        conn.execute(
            "UPDATE jobs SET status = 'failed', completed_at = datetime('now'), error = ?1 WHERE id = ?2",
            params![error, id],
        )?;
    } else {
        let shift = u32::try_from(attempt).unwrap_or(0).min(20);
        let delay_secs = (5i64 << shift).min(300);
        conn.execute(
            "UPDATE jobs
                SET status = 'queued',
                    locked_by = NULL,
                    locked_at = NULL,
                    run_at = datetime('now', '+' || ?1 || ' seconds'),
                    error = ?2
              WHERE id = ?3",
            params![delay_secs, error, id],
        )?;
    }
    Ok(())
}

pub(crate) fn park_job(conn: &Connection, id: i64) -> Result<()> {
    conn.execute(
        "UPDATE jobs SET status = 'awaiting_approval', completed_at = NULL WHERE id = ?1",
        params![id],
    )?;
    Ok(())
}

const INTERRUPT_UNSAFE_KINDS: &[&str] = &["create_ai_note", "run_workflow"];

pub(crate) const INTERRUPTED_REQUEUE_NOTE: &str =
    "Interrupted: background work was stopped while this job ran - requeued";

pub(crate) const INTERRUPTED_FAILURE_NOTE: &str = "Interrupted: background work was stopped \
     while this job was sending to Help Scout, so it was NOT run again automatically (a \
     second run could repeat what it sent). Check the conversation on the platform, then \
     run it again only if nothing arrived.";

#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct InterruptedJobs {
    pub requeued: usize,
    pub failed: usize,
}

pub(crate) fn close_interrupted_jobs(
    conn: &Connection,
    interrupted: &[i64],
) -> Result<InterruptedJobs> {
    let mut summary = InterruptedJobs::default();
    for id in interrupted {
        let kind: Option<String> = conn
            .query_row(
                "SELECT type FROM jobs WHERE id = ?1 AND status = 'running'",
                params![id],
                |r| r.get(0),
            )
            .ok();
        let Some(kind) = kind else { continue };
        if INTERRUPT_UNSAFE_KINDS.contains(&kind.as_str()) {
            conn.execute(
                "UPDATE jobs
                    SET status = 'failed', completed_at = datetime('now'),
                        locked_by = NULL, locked_at = NULL, error = ?2
                  WHERE id = ?1",
                params![id, INTERRUPTED_FAILURE_NOTE],
            )?;
            summary.failed += 1;
        } else {
            conn.execute(
                "UPDATE jobs
                    SET status = 'queued', attempt = MAX(attempt - 1, 0),
                        locked_by = NULL, locked_at = NULL, run_at = NULL,
                        started_at = NULL, error = ?2
                  WHERE id = ?1",
                params![id, INTERRUPTED_REQUEUE_NOTE],
            )?;
            summary.requeued += 1;
        }
    }
    Ok(summary)
}

pub(crate) fn interrupted_job_ids(
    conn: &Connection,
    older_than_minutes: Option<i64>,
    executing: &std::collections::HashSet<i64>,
) -> Result<Vec<i64>> {
    let sql = match older_than_minutes {
        Some(minutes) => format!(
            "SELECT id FROM jobs
              WHERE status = 'running' AND started_at < datetime('now', '-{minutes} minutes')
              ORDER BY id"
        ),
        None => "SELECT id FROM jobs WHERE status = 'running' ORDER BY id".to_string(),
    };
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |r| r.get::<_, i64>(0))?;
    Ok(rows
        .filter_map(|row| row.ok())
        .filter(|id| !executing.contains(id))
        .collect())
}

#[allow(clippy::too_many_arguments)]
pub fn audit(
    conn: &Connection,
    actor: &str,
    action: &str,
    conversation_id: Option<i64>,
    before_state: Option<&str>,
    after_state: Option<&str>,
    remote_operation: Option<&str>,
    remote_result: Option<&str>,
    ai_involvement: bool,
) -> Result<()> {
    audit_entry(
        conn,
        actor,
        action,
        conversation_id,
        before_state,
        after_state,
        remote_operation,
        remote_result,
        ai_involvement,
        None,
        None,
    )
}

#[allow(clippy::too_many_arguments)]
pub fn audit_entry(
    conn: &Connection,
    actor: &str,
    action: &str,
    conversation_id: Option<i64>,
    before_state: Option<&str>,
    after_state: Option<&str>,
    remote_operation: Option<&str>,
    remote_result: Option<&str>,
    ai_involvement: bool,
    job_id: Option<i64>,
    correlation_id: Option<&str>,
) -> Result<()> {
    conn.execute(
        "INSERT INTO audit_log (timestamp, actor, action, conversation_id, before_state,
             after_state, remote_operation, remote_result, ai_involvement, job_id, correlation_id)
         VALUES (datetime('now'), ?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        params![
            actor,
            action,
            conversation_id,
            before_state,
            after_state,
            remote_operation,
            remote_result,
            i64::from(ai_involvement),
            job_id,
            correlation_id
        ],
    )?;
    Ok(())
}

pub(crate) fn record_outbound_attempt(
    conn: &Connection,
    job_id: i64,
    attempt: i64,
    summary: &str,
    status_code: Option<i64>,
    response_body: Option<&str>,
    latency_ms: Option<i64>,
) -> Result<()> {
    let summary: String = cap_chars(summary, 500);
    let body: Option<String> = response_body.map(|b| cap_chars(b, 2000));
    conn.execute(
        "INSERT INTO outbound_attempts (outbound_job_id, attempt, request_summary,
             status_code, response_body, latency_ms)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
        params![job_id, attempt, summary, status_code, body, latency_ms],
    )?;
    Ok(())
}

pub fn log_error(conn: &Connection, service: &str, message: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO application_errors (timestamp, service, message) VALUES (datetime('now'), ?1, ?2)",
        params![service, message],
    )?;
    Ok(())
}

#[cfg(test)]
mod batch20_audit24_tests {
    use super::*;

    #[test]
    fn audit24_complete_with_result_pins_the_output_to_the_job_row() {
        let mut conn = Connection::open_in_memory().expect("db");
        ensure_jobs_table(&conn).expect("ensure");
        let job_id = enqueue_on(&conn, "ai", "rewrite_composer", "{}", 3, 2).expect("enqueue");
        let claimed = claim_next(&mut conn, Some("ai"))
            .expect("claim")
            .expect("one job");
        assert_eq!(claimed.id, job_id);

        complete_with_result(&conn, job_id, "rewritten text").expect("complete");
        let (status, result): (String, Option<String>) = conn
            .query_row(
                "SELECT status, result FROM jobs WHERE id = ?1",
                params![job_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .expect("job row");
        assert_eq!(status, "completed");
        assert_eq!(result.as_deref(), Some("rewritten text"));

        assert!(complete_with_result(&conn, job_id, "again").is_err());
    }

    #[test]
    fn audit24_old_databases_gain_the_result_column_lazily() {
        let mut conn = Connection::open_in_memory().expect("db");
        conn.execute_batch(
            "CREATE TABLE jobs (
                id            INTEGER PRIMARY KEY AUTOINCREMENT,
                queue         TEXT    NOT NULL,
                type          TEXT    NOT NULL,
                priority      INTEGER NOT NULL DEFAULT 2,
                status        TEXT    NOT NULL DEFAULT 'queued',
                payload       TEXT,
                attempt       INTEGER DEFAULT 0,
                max_attempts  INTEGER DEFAULT 3,
                error         TEXT,
                run_at        TEXT,
                locked_by     TEXT,
                locked_at     TEXT,
                created_at    TEXT    NOT NULL DEFAULT (datetime('now')),
                started_at    TEXT,
                completed_at  TEXT
            );",
        )
        .expect("legacy schema");
        conn.execute(
            "INSERT INTO jobs (queue, type, status, payload, run_at)
             VALUES ('ai', 'translate_composer', 'queued', '{}', datetime('now'))",
            [],
        )
        .expect("legacy row");
        let legacy_id = conn.last_insert_rowid();
        let before = conn.query_row(
            "SELECT type, result FROM jobs WHERE id = ?1",
            params![legacy_id],
            |r| Ok((r.get::<_, String>(0)?, r.get::<_, Option<String>>(1)?)),
        );
        assert!(
            before.is_err(),
            "the legacy row must be unreadable before the heal (no result column)"
        );
        ensure_jobs_table(&conn).expect("heal");
        let (kind, result): (String, Option<String>) = conn
            .query_row(
                "SELECT type, result FROM jobs WHERE id = ?1",
                params![legacy_id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .expect("read after heal");
        assert_eq!(kind, "translate_composer");
        assert!(result.is_none());
        claim_next(&mut conn, Some("ai"))
            .expect("claim")
            .expect("job");
        complete_with_result(&conn, legacy_id, "translated text").expect("complete");
        let result: Option<String> = conn
            .query_row(
                "SELECT result FROM jobs WHERE id = ?1",
                params![legacy_id],
                |r| r.get(0),
            )
            .expect("row");
        assert_eq!(result, Some("translated text".to_string()));
    }
}

#[cfg(test)]
mod interrupted_job_tests {
    use super::*;

    fn running_job(conn: &mut Connection, kind: &str) -> i64 {
        let id = enqueue(conn, kind, "{}").expect("enqueue");
        claim_next(conn, None).expect("claim").expect("one job");
        id
    }

    fn state(conn: &Connection, id: i64) -> (String, i64, Option<String>) {
        conn.query_row(
            "SELECT status, attempt, run_at FROM jobs WHERE id = ?1",
            params![id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .expect("job row")
    }

    #[test]
    fn interrupted_sync_job_goes_back_in_the_queue_without_spending_an_attempt() {
        let mut conn = Connection::open_in_memory().expect("db");
        ensure_jobs_table(&conn).expect("ensure");
        let id = running_job(&mut conn, "sync_conversation");
        conn.execute(
            "UPDATE jobs SET run_at = datetime('now', '+300 seconds') WHERE id = ?1",
            params![id],
        )
        .expect("backoff gate");

        let summary = close_interrupted_jobs(&conn, &[id]).expect("close");

        assert_eq!(
            summary,
            InterruptedJobs {
                requeued: 1,
                failed: 0
            }
        );
        let (status, attempt, run_at) = state(&conn, id);
        assert_eq!(status, "queued");
        assert_eq!(attempt, 0, "the interrupted attempt is not spent");
        assert!(
            run_at.is_none(),
            "an interrupted job must not inherit a failure back-off gate"
        );
        let error: String = conn
            .query_row("SELECT error FROM jobs WHERE id = ?1", params![id], |r| {
                r.get(0)
            })
            .expect("error");
        assert_eq!(error, INTERRUPTED_REQUEUE_NOTE);
    }

    #[test]
    fn interrupted_job_with_an_unverifiable_remote_effect_is_not_run_again() {
        let mut conn = Connection::open_in_memory().expect("db");
        ensure_jobs_table(&conn).expect("ensure");
        for kind in INTERRUPT_UNSAFE_KINDS {
            let id = running_job(&mut conn, kind);

            let summary = close_interrupted_jobs(&conn, &[id]).expect("close");

            assert_eq!(
                summary,
                InterruptedJobs {
                    requeued: 0,
                    failed: 1
                }
            );
            let (status, _, _) = state(&conn, id);
            assert_eq!(status, "failed", "{kind} must never be re-run blind");
            let error: String = conn
                .query_row("SELECT error FROM jobs WHERE id = ?1", params![id], |r| {
                    r.get(0)
                })
                .expect("error");
            assert!(
                error.contains("NOT run again automatically"),
                "the user must be told what to do: {error}"
            );
        }
    }

    #[test]
    fn a_job_that_finished_on_its_own_is_left_alone() {
        let mut conn = Connection::open_in_memory().expect("db");
        ensure_jobs_table(&conn).expect("ensure");
        let id = running_job(&mut conn, "sync_conversation");
        complete(&conn, id).expect("complete");

        let summary = close_interrupted_jobs(&conn, &[id, id + 99]).expect("close");

        assert_eq!(summary, InterruptedJobs::default());
        assert_eq!(state(&conn, id).0, "completed");
    }

    #[test]
    fn interrupted_job_ids_skip_live_tasks_and_honour_the_age_threshold() {
        let mut conn = Connection::open_in_memory().expect("db");
        ensure_jobs_table(&conn).expect("ensure");
        let fresh = running_job(&mut conn, "sync_conversation");
        let old = running_job(&mut conn, "sync_tags");
        conn.execute(
            "UPDATE jobs SET started_at = datetime('now', '-45 minutes') WHERE id = ?1",
            params![old],
        )
        .expect("age the row");
        let live: std::collections::HashSet<i64> = [fresh].into_iter().collect();

        assert_eq!(
            interrupted_job_ids(&conn, None, &Default::default()).expect("ids"),
            vec![fresh, old],
            "at start every running row was interrupted by an earlier run"
        );
        assert_eq!(
            interrupted_job_ids(&conn, Some(30), &live).expect("ids"),
            vec![old],
            "the sweep only takes rows with no live task behind them"
        );
    }
}
