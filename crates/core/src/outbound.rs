use rusqlite::{Connection, params};

use crate::error::Result;
use crate::textutil::cap_chars;

pub(crate) const OUTBOUND_BATCH_PER_TICK: usize = 4;

pub(crate) const OUTBOUND_MAX_ATTEMPTS: i64 = 3;

#[derive(Debug, Clone)]
pub(crate) struct OutboundJob {
    pub id: i64,
    pub kind: String,
    pub conversation_local_id: Option<i64>,
    pub payload: String,
    pub attempts: i64,
}

pub(crate) fn claim_next(conn: &mut Connection) -> Result<Option<OutboundJob>> {
    let tx = conn.transaction()?;
    let row: Option<(i64, String, Option<i64>, String, i64)> = {
        let mut stmt = tx.prepare(
            "SELECT id, kind, conversation_id, payload, attempts
               FROM outbound_jobs
              WHERE status = 'queued' AND updated_at <= datetime('now')
              ORDER BY id ASC
              LIMIT 1;",
        )?;
        match stmt.query_row([], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, Option<i64>>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
            ))
        }) {
            Ok(v) => Some(v),
            Err(rusqlite::Error::QueryReturnedNoRows) => None,
            Err(other) => return Err(other.into()),
        }
    };
    let Some((id, kind, conversation_local_id, payload, attempts)) = row else {
        return Ok(None);
    };
    tx.execute(
        "UPDATE outbound_jobs SET status = 'sending', updated_at = datetime('now') WHERE id = ?1",
        params![id],
    )?;
    tx.commit()?;
    Ok(Some(OutboundJob {
        id,
        kind,
        conversation_local_id,
        payload,
        attempts,
    }))
}

pub(crate) fn mark_confirmed(conn: &Connection, id: i64, remote_result: &str) -> Result<()> {
    conn.execute(
        "UPDATE outbound_jobs
            SET status = 'confirmed', attempts = attempts + 1, error = NULL,
                remote_result = ?2, confirmed_at = datetime('now'),
                updated_at = datetime('now')
          WHERE id = ?1",
        params![id, remote_result],
    )?;
    Ok(())
}

pub(crate) fn mark_failed(
    conn: &Connection,
    id: i64,
    error: &str,
    retryable: bool,
) -> Result<bool> {
    let error: String = cap_chars(error, 1000);
    let row: Option<(i64, i64)> = conn
        .prepare("SELECT attempts, max_attempts FROM outbound_jobs WHERE id = ?1")?
        .query_row(params![id], |r| Ok((r.get(0)?, r.get(1)?)))
        .ok();
    let Some((attempts, max_attempts)) = row else {
        return Ok(false);
    };
    let max_attempts = if max_attempts <= 0 {
        OUTBOUND_MAX_ATTEMPTS
    } else {
        max_attempts
    };
    let will_retry = retryable && attempts < max_attempts;
    if will_retry {
        let shift = u32::try_from(attempts).unwrap_or(0).min(16);
        let delay_secs = (5i64 << shift).min(300);
        conn.execute(
            "UPDATE outbound_jobs
                SET status = 'queued', attempts = attempts + 1, error = ?2,
                    updated_at = datetime('now', '+' || ?3 || ' seconds')
              WHERE id = ?1",
            params![id, error, delay_secs],
        )?;
    } else {
        conn.execute(
            "UPDATE outbound_jobs
                SET status = 'failed', attempts = attempts + 1, error = ?2,
                    updated_at = datetime('now')
              WHERE id = ?1",
            params![id, error],
        )?;
    }
    Ok(will_retry)
}

pub(crate) const INTERRUPTED_MESSAGE: &str = "Delivery was interrupted before Help Scout confirmed it \
     (the app stopped or restarted mid-send). The reply was NOT sent again automatically to avoid a \
     duplicate: open the conversation on the platform, then retry only if it is missing.";

pub(crate) fn fail_interrupted_sending(conn: &Connection) -> Result<usize> {
    let n = conn.execute(
        "UPDATE outbound_jobs
            SET status = 'failed', attempts = attempts + 1, error = ?1, updated_at = datetime('now')
          WHERE status = 'sending'",
        params![INTERRUPTED_MESSAGE],
    )?;
    if n > 0 {
        tracing::warn!(
            count = n,
            operation = "outbound_interrupted",
            "Outbound job(s) were interrupted mid-send and marked failed instead of being re-sent"
        );
    }
    Ok(n)
}

pub(crate) fn requeue_claimed(conn: &Connection, id: i64) -> Result<()> {
    conn.execute(
        "UPDATE outbound_jobs SET status = 'queued', updated_at = datetime('now')
          WHERE id = ?1 AND status = 'sending'",
        params![id],
    )?;
    Ok(())
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct OutboundStats {
    pub queued: i64,
    pub sending: i64,
    pub confirmed: i64,
    pub failed: i64,
}

pub fn stats(conn: &Connection) -> OutboundStats {
    conn.query_row(
        "SELECT SUM(CASE WHEN status='queued' THEN 1 ELSE 0 END),
                SUM(CASE WHEN status='sending' THEN 1 ELSE 0 END),
                SUM(CASE WHEN status='confirmed' THEN 1 ELSE 0 END),
                SUM(CASE WHEN status='failed' THEN 1 ELSE 0 END)
         FROM outbound_jobs",
        [],
        |r| {
            Ok(OutboundStats {
                queued: r.get::<_, Option<i64>>(0)?.unwrap_or(0),
                sending: r.get::<_, Option<i64>>(1)?.unwrap_or(0),
                confirmed: r.get::<_, Option<i64>>(2)?.unwrap_or(0),
                failed: r.get::<_, Option<i64>>(3)?.unwrap_or(0),
            })
        },
    )
    .unwrap_or_default()
}

#[derive(Debug, Clone, PartialEq)]
pub struct LatestOutbound {
    pub kind: String,
    pub status: String,
    pub error: Option<String>,
    pub updated_at: String,
}

pub fn latest_for_conversation(conn: &Connection, conversation_id: i64) -> Option<LatestOutbound> {
    conn.query_row(
        "SELECT kind, status, error, updated_at FROM outbound_jobs
          WHERE conversation_id = ?1 AND kind IN
                ('create_reply','create_note','update_status','assign',
                 'update_tags','snooze','unsnooze')
          ORDER BY id DESC LIMIT 1",
        params![conversation_id],
        |r| {
            Ok(LatestOutbound {
                kind: r.get(0)?,
                status: r.get(1)?,
                error: r.get(2)?,
                updated_at: r.get(3)?,
            })
        },
    )
    .ok()
}

pub(crate) fn apply_m051(conn: &Connection) -> Result<()> {
    conn.execute_batch(
        "UPDATE outbound_jobs SET max_attempts = 3
          WHERE max_attempts IS NULL OR max_attempts < 3;
         UPDATE outbound_jobs SET status = 'queued', updated_at = datetime('now')
          WHERE status = 'sending';
         UPDATE application_settings SET value = '1', updated_at = datetime('now')
          WHERE key = 'sync_interval_minutes' AND value = '5';
         UPDATE app_state SET schema_version = 42 WHERE id = 1;",
    )?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn db() -> crate::db::DbHandle {
        let mut conn = Connection::open_in_memory().expect("in-memory db");
        crate::bootstrap::apply_all(&mut conn).expect("migrations");
        crate::db::DbHandle::new(conn)
    }

    fn enqueue_job(conn: &Connection, kind: &str) -> i64 {
        conn.execute(
            "INSERT INTO outbound_jobs (kind, conversation_id, payload, status, max_attempts)
             VALUES (?1, NULL, '{}', 'queued', 3)",
            params![kind],
        )
        .unwrap();
        conn.last_insert_rowid()
    }

    #[test]
    fn claim_marks_sending_and_returns_payload() {
        let handle = db();
        let mut guard = handle.write_guard();
        let id = enqueue_job(&guard, "create_reply");
        let claimed = claim_next(&mut guard).expect("claim").expect("one job");
        assert_eq!(claimed.id, id);
        assert_eq!(claimed.kind, "create_reply");
        assert_eq!(claimed.attempts, 0);
        let status: String = guard
            .query_row(
                "SELECT status FROM outbound_jobs WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(status, "sending");
        assert!(
            claim_next(&mut guard).expect("claim").is_none(),
            "a sending row must not be claimable"
        );
        mark_confirmed(&guard, id, "ok").unwrap();
    }

    #[test]
    fn failed_retry_uses_backoff_gate() {
        let handle = db();
        let conn = handle.write_guard();
        let id = enqueue_job(&conn, "create_reply");
        let retry = mark_failed(&conn, id, "boom", true).expect("mark");
        assert!(retry, "first retryable failure must re-queue");
        let status: String = conn
            .query_row(
                "SELECT status FROM outbound_jobs WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(status, "queued");
        let gated: bool = conn
            .query_row(
                "SELECT updated_at > datetime('now') FROM outbound_jobs WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .unwrap();
        assert!(gated, "retry must be gated on a future updated_at");
    }

    #[test]
    fn failed_exhausted_marks_failed() {
        let handle = db();
        let conn = handle.write_guard();
        let id = enqueue_job(&conn, "create_reply");
        conn.execute(
            "UPDATE outbound_jobs SET attempts = 3 WHERE id = ?1",
            params![id],
        )
        .unwrap();
        let retry = mark_failed(&conn, id, "permanent boom", true).expect("mark");
        assert!(!retry, "exhausted attempts must not re-queue");
        let status: String = conn
            .query_row(
                "SELECT status FROM outbound_jobs WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(status, "failed");
    }

    #[test]
    fn non_retryable_failure_is_terminal() {
        let handle = db();
        let conn = handle.write_guard();
        let id = enqueue_job(&conn, "create_reply");
        let retry = mark_failed(&conn, id, "400 bad request", false).expect("mark");
        assert!(!retry, "non-retryable failures must not re-queue");
        let status: String = conn
            .query_row(
                "SELECT status FROM outbound_jobs WHERE id = ?1",
                params![id],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(status, "failed");
    }

    #[test]
    fn confirmed_records_remote_result() {
        let handle = db();
        let conn = handle.write_guard();
        let id = enqueue_job(&conn, "create_note");
        mark_confirmed(&conn, id, "thread 98765").expect("confirm");
        let (status, result): (String, Option<String>) = conn
            .query_row(
                "SELECT status, remote_result FROM outbound_jobs WHERE id = ?1",
                params![id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .unwrap();
        assert_eq!(status, "confirmed");
        assert_eq!(result.as_deref(), Some("thread 98765"));
    }

    #[test]
    fn interrupted_sending_rows_fail_instead_of_being_resent() {
        let handle = db();
        let mut conn = handle.write_guard();
        let id = enqueue_job(&conn, "create_reply");
        conn.execute(
            "UPDATE outbound_jobs SET status = 'sending', updated_at = datetime('now') WHERE id = ?1",
            params![id],
        )
        .unwrap();
        let stale = enqueue_job(&conn, "create_note");
        conn.execute(
            "UPDATE outbound_jobs SET status = 'sending',
                 updated_at = datetime('now', '-30 minutes') WHERE id = ?1",
            params![stale],
        )
        .unwrap();

        assert_eq!(fail_interrupted_sending(&conn).unwrap(), 2);

        for job in [id, stale] {
            let (status, error, attempts): (String, String, i64) = conn
                .query_row(
                    "SELECT status, error, attempts FROM outbound_jobs WHERE id = ?1",
                    params![job],
                    |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
                )
                .unwrap();
            assert_eq!(
                status, "failed",
                "an interrupted send must never be re-queued"
            );
            assert!(
                error.contains("NOT sent again automatically"),
                "the user must be told to check the platform: {error}"
            );
            assert_eq!(attempts, 1, "the interrupted attempt is counted");
        }
        assert!(
            claim_next(&mut conn).expect("claim").is_none(),
            "nothing interrupted is claimable"
        );
    }

    #[test]
    fn confirmed_and_queued_rows_are_untouched_by_the_interrupted_sweep() {
        let handle = db();
        let conn = handle.write_guard();
        let queued = enqueue_job(&conn, "create_reply");
        let confirmed = enqueue_job(&conn, "create_note");
        mark_confirmed(&conn, confirmed, "ok").unwrap();

        assert_eq!(fail_interrupted_sending(&conn).unwrap(), 0);

        let status: String = conn
            .query_row(
                "SELECT status FROM outbound_jobs WHERE id = ?1",
                params![queued],
                |r| r.get(0),
            )
            .unwrap();
        assert_eq!(status, "queued");
    }

    #[test]
    fn stats_and_latest_for_conversation_read_the_queue() {
        let handle = db();
        let conn = handle.write_guard();
        conn.execute(
            "INSERT INTO conversations (remote_id, number, subject, status)
             VALUES (700, 7, 'queue test', 'active')",
            [],
        )
        .unwrap();
        let conv = conn.last_insert_rowid();
        let a = enqueue_job(&conn, "create_reply");
        conn.execute(
            "UPDATE outbound_jobs SET conversation_id = ?1 WHERE id = ?2",
            params![conv, a],
        )
        .unwrap();
        mark_confirmed(&conn, a, "delivered").unwrap();
        enqueue_job(&conn, "create_note");
        let s = stats(&conn);
        assert_eq!(s.confirmed, 1);
        assert_eq!(s.queued, 1);
        let latest = latest_for_conversation(&conn, conv).expect("latest");
        assert_eq!(latest.kind, "create_reply");
        assert_eq!(latest.status, "confirmed");
    }
}
