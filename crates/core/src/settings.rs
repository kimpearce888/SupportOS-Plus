use std::path::Path;

use rusqlite::{Connection, OptionalExtension, params};

use crate::crypto::{self, KEY_LEN, NONCE_LEN};
use crate::error::{Error, Result};

static MASTER_KEY: std::sync::RwLock<Option<[u8; KEY_LEN]>> = std::sync::RwLock::new(None);

pub fn init_master_key(path: &Path) -> Result<()> {
    init_master_key_checked(path, None)
}

pub fn init_master_key_for_db(path: &Path, conn: &Connection) -> Result<()> {
    init_master_key_checked(path, Some(conn))
}

fn init_master_key_checked(path: &Path, conn: Option<&Connection>) -> Result<()> {
    if MASTER_KEY
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .is_some()
    {
        return Ok(());
    }
    let key = match std::fs::read(path) {
        Ok(bytes) => match <[u8; KEY_LEN]>::try_from(bytes.as_slice()) {
            Ok(key) => key,
            Err(_) => {
                return Err(Error::Config(format!(
                    "secrets master key at {} has the wrong length; refusing to overwrite it",
                    path.display()
                )));
            }
        },
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
            if let Some(conn) = conn {
                let stored = stored_secret_count(conn)?;
                if stored > 0 {
                    tracing::error!(
                        path = %path.display(),
                        stored,
                        "secrets master key file is missing while the database still holds \
                         encrypted secrets; no replacement key was created. Restore the key file \
                         and restart, or save the Help Scout credentials in Settings to start a \
                         new key"
                    );
                    return Ok(());
                }
            }
            let mut key = [0u8; KEY_LEN];
            rand::fill(&mut key);
            crypto::write_key_file(path, &key)?;
            key
        }
        Err(e) => return Err(Error::Io(e)),
    };
    let mut slot = MASTER_KEY.write().unwrap_or_else(|e| e.into_inner());
    slot.get_or_insert(key);
    Ok(())
}

fn stored_secret_count(conn: &Connection) -> Result<usize> {
    let exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'secrets')",
        [],
        |r| r.get(0),
    )?;
    if !exists {
        return Ok(0);
    }
    let stored: i64 = conn.query_row("SELECT COUNT(*) FROM secrets", [], |r| r.get(0))?;
    Ok(stored as usize)
}

#[cfg(test)]
pub(crate) fn set_master_key_for_tests(key: [u8; KEY_LEN]) {
    *MASTER_KEY.write().expect("master key lock") = Some(key);
}

#[cfg(test)]
pub(crate) fn clear_master_key_for_tests() {
    *MASTER_KEY.write().expect("master key lock") = None;
}

#[cfg(test)]
pub(crate) static SECRETS_TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub(crate) fn master_key_available() -> bool {
    MASTER_KEY
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .is_some()
}

fn master_key() -> Result<[u8; KEY_LEN]> {
    MASTER_KEY
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .ok_or_else(|| {
            Error::Config(
                "secrets master key is unavailable: its key file is missing or was not loaded \
                 at start; restore secrets.key next to the database and restart"
                    .into(),
            )
        })
}

pub fn key_file_for(db_path: &Path) -> std::path::PathBuf {
    db_path
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .join("secrets.key")
}

pub fn secrets_key_missing(conn: &Connection) -> bool {
    crate::db::db_file_path(conn).is_some_and(|db_path| {
        !key_file_for(&db_path).exists() && stored_secret_count(conn).unwrap_or(0) > 0
    })
}

pub fn start_new_master_key_for_db(conn: &Connection) -> Result<()> {
    if master_key_available() {
        return Ok(());
    }
    let key_path = crate::db::db_file_path(conn)
        .map(|db_path| key_file_for(&db_path))
        .ok_or_else(|| {
            Error::Config(
                "this database has no folder, so no secrets key file can be created for it".into(),
            )
        })?;
    if key_path.exists() {
        return Err(Error::Config(format!(
            "a key file is present at {} again; restart SupportOS+ to use it",
            key_path.display()
        )));
    }
    let mut key = [0u8; KEY_LEN];
    rand::fill(&mut key);
    crypto::write_key_file(&key_path, &key)?;
    let discarded = if stored_secret_count(conn)? > 0 {
        conn.execute("DELETE FROM secrets", [])?
    } else {
        0
    };
    crate::log_failure(
        crate::audit::log_event(
            conn,
            "warn",
            "settings",
            "a new secrets master key was started at the user's request; stored secrets \
             that only the previous key could read were discarded and must be entered again",
            None,
            None,
        ),
        "write the diagnostics event",
    );
    tracing::warn!(
        path = %key_path.display(),
        discarded,
        "a new secrets master key was started at the user's request; stored secrets that \
         only the previous key could read were discarded"
    );
    *MASTER_KEY.write().unwrap_or_else(|e| e.into_inner()) = Some(key);
    Ok(())
}

const ENVELOPE_V1: u8 = 0x01;
const ENVELOPE_V2: u8 = 0x02;

fn binding(key: &str) -> Vec<u8> {
    let mut bound = Vec::with_capacity(16 + key.len());
    bound.extend_from_slice(b"supportos-secret:");
    bound.extend_from_slice(key.as_bytes());
    bound
}

pub(crate) fn set_secret(conn: &Connection, key: &str, plaintext: &[u8]) -> Result<()> {
    let mk = master_key()?;
    let (nonce, ciphertext) = crypto::encrypt_bound(&mk, plaintext, &binding(key))?;
    let mut blob = Vec::with_capacity(1 + NONCE_LEN + ciphertext.len());
    blob.push(ENVELOPE_V2);
    blob.extend_from_slice(&nonce);
    blob.extend_from_slice(&ciphertext);
    conn.execute(
        "INSERT INTO secrets (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, blob],
    )?;
    Ok(())
}

pub fn get_secret(conn: &Connection, key: &str) -> Result<Option<Vec<u8>>> {
    let blob = conn
        .prepare("SELECT value FROM secrets WHERE key = ?1")?
        .query_row(params![key], |r| r.get::<_, Vec<u8>>(0))
        .optional()?;
    let Some(blob) = blob else { return Ok(None) };
    if blob.len() < 1 + NONCE_LEN || (blob[0] != ENVELOPE_V1 && blob[0] != ENVELOPE_V2) {
        return Err(Error::Config(format!(
            "secret {key:?} has a corrupt or unsupported envelope"
        )));
    }
    let mk = master_key()?;
    let nonce = &blob[1..1 + NONCE_LEN];
    let ciphertext = &blob[1 + NONCE_LEN..];
    let plaintext = if blob[0] == ENVELOPE_V2 {
        crypto::decrypt_bound(&mk, nonce, ciphertext, &binding(key))
    } else {
        crypto::decrypt(&mk, nonce, ciphertext)
    }
    .map_err(|e| Error::Config(format!("secret {key:?} could not be decrypted: {e}")))?;
    Ok(Some(plaintext))
}

pub(crate) fn apply_m066_secret_binding(conn: &Connection) -> Result<()> {
    if master_key().is_err() {
        tracing::warn!(
            "secrets master key not initialized; leaving unbound secret envelopes in place for now"
        );
        return Ok(());
    }
    let legacy: Vec<(String, Vec<u8>)> = conn
        .prepare("SELECT key, value FROM secrets")?
        .query_map([], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, Vec<u8>>(1)?))
        })?
        .flatten()
        .filter(|(_, blob)| blob.first() == Some(&ENVELOPE_V1))
        .collect();
    for (key, blob) in legacy {
        let nonce = &blob[1..1 + NONCE_LEN];
        let plaintext = crypto::decrypt(&master_key()?, nonce, &blob[1 + NONCE_LEN..])?;
        set_secret(conn, &key, &plaintext)?;
    }
    Ok(())
}

pub(crate) fn apply_m049_secret_envelope(conn: &Connection) -> Result<()> {
    if master_key().is_err() {
        tracing::warn!(
            "secrets master key not initialized; leaving plaintext webhook_secret in place for now"
        );
        return Ok(());
    }
    if let Some(legacy) = get_string(conn, "webhook_secret")? {
        if !legacy.is_empty() {
            set_secret(conn, "webhook_secret", legacy.as_bytes())?;
            tracing::info!("migrated plaintext webhook_secret into the encrypted envelope");
        }
        conn.execute(
            "DELETE FROM application_settings WHERE key = 'webhook_secret'",
            [],
        )?;
    }
    Ok(())
}

pub fn get_string(conn: &Connection, key: &str) -> Result<Option<String>> {
    let v: Option<String> = conn
        .prepare("SELECT value FROM application_settings WHERE key = ?1")?
        .query_row(params![key], |r| r.get::<_, String>(0))
        .optional()?;
    Ok(v)
}

pub fn set_string(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.execute(
        "INSERT INTO application_settings (key, value) VALUES (?1, ?2)
         ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

pub fn get_bool(conn: &Connection, key: &str, default: bool) -> Result<bool> {
    Ok(match get_string(conn, key)? {
        None => default,
        Some(s) => match s.as_str() {
            "true" => true,
            "false" => false,
            other => {
                return Err(Error::Config(format!(
                    "settings key {key:?} = {other:?}; expected \"true\" or \"false\""
                )));
            }
        },
    })
}

pub fn set_bool(conn: &Connection, key: &str, value: bool) -> Result<()> {
    set_string(conn, key, if value { "true" } else { "false" })
}

pub const VECTOR_INDEX_ENABLED_KEY: &str = "vector_index_enabled";

const LEGACY_VECTOR_INDEX_ENABLED_KEY: &str = "qdrant_enabled";

pub(crate) fn apply_m064_vector_index_setting_key(conn: &Connection) -> Result<()> {
    let Some(legacy) = get_string(conn, LEGACY_VECTOR_INDEX_ENABLED_KEY)? else {
        return Ok(());
    };
    if get_string(conn, VECTOR_INDEX_ENABLED_KEY)?.is_none() {
        set_string(conn, VECTOR_INDEX_ENABLED_KEY, &legacy)?;
    }
    conn.execute(
        "DELETE FROM application_settings WHERE key = ?1",
        params![LEGACY_VECTOR_INDEX_ENABLED_KEY],
    )?;
    Ok(())
}

pub(crate) fn get_int(conn: &Connection, key: &str, default: i64) -> Result<i64> {
    Ok(match get_string(conn, key)? {
        None => default,
        Some(s) => match s.trim().parse::<i64>() {
            Ok(v) => v,
            Err(err) => {
                tracing::warn!(
                    "settings: key {key:?} holds non-integer value {s:?} ({err}); \
                     falling back to default {default}"
                );
                default
            }
        },
    })
}

pub fn get_i64(conn: &Connection, key: &str, default: i64) -> Result<i64> {
    Ok(match get_string(conn, key)? {
        None => default,
        Some(s) => s.parse().map_err(|_| {
            Error::Config(format!("settings key {key:?} = {s:?}; expected an integer"))
        })?,
    })
}

pub fn set_i64(conn: &Connection, key: &str, value: i64) -> Result<()> {
    set_string(conn, key, &value.to_string())
}

pub(crate) fn get_json<T: serde::de::DeserializeOwned>(
    conn: &Connection,
    key: &str,
) -> Result<Option<T>> {
    match get_string(conn, key)? {
        None => Ok(None),
        Some(s) => {
            let v = serde_json::from_str(&s).map_err(|e| {
                Error::Config(format!("settings key {key:?} is not valid JSON: {e}"))
            })?;
            Ok(Some(v))
        }
    }
}

pub(crate) fn set_json<T: serde::Serialize>(conn: &Connection, key: &str, value: &T) -> Result<()> {
    let s = serde_json::to_string(value)
        .map_err(|e| Error::Config(format!("settings key {key:?} failed to serialize: {e}")))?;
    set_string(conn, key, &s)
}

pub(crate) fn has_secret(conn: &Connection, key: &str) -> Result<bool> {
    let exists: bool = conn.query_row(
        "SELECT EXISTS(SELECT 1 FROM secrets WHERE key = ?1)",
        params![key],
        |r| r.get(0),
    )?;
    Ok(exists)
}

pub fn delete_secret(conn: &Connection, key: &str) -> Result<bool> {
    let rows = conn.execute("DELETE FROM secrets WHERE key = ?1", params![key])?;
    Ok(rows > 0)
}

pub fn first_run_done(conn: &Connection) -> Result<bool> {
    let v: i64 = conn.query_row(
        "SELECT first_run_done FROM app_state WHERE id = 1",
        [],
        |r| r.get(0),
    )?;
    Ok(v != 0)
}

pub fn mark_first_run_done(conn: &Connection) -> Result<()> {
    conn.execute("UPDATE app_state SET first_run_done = 1 WHERE id = 1", [])?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bound_secret_cannot_be_copied_under_another_name() {
        let _key_guard = SECRETS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let conn = migrated_conn();
        set_master_key_for_tests([5u8; KEY_LEN]);
        set_secret(&conn, "first", b"one").expect("set first");
        set_secret(&conn, "second", b"two").expect("set second");

        conn.execute(
            "UPDATE secrets SET value = (SELECT value FROM secrets WHERE key = 'first') \
             WHERE key = 'second'",
            [],
        )
        .expect("copy the first envelope under the second name");
        assert!(
            get_secret(&conn, "second").is_err(),
            "a value stored under another name must not decrypt"
        );
        assert_eq!(
            get_secret(&conn, "first").expect("unchanged").as_deref(),
            Some(b"one".as_slice())
        );
        clear_master_key_for_tests();
    }

    #[test]
    fn legacy_envelopes_still_decrypt_and_are_rebound_at_boot() {
        let _key_guard = SECRETS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let conn = migrated_conn();
        set_master_key_for_tests([5u8; KEY_LEN]);
        let (nonce, ciphertext) =
            crypto::encrypt(&[5u8; KEY_LEN], b"old-value").expect("legacy envelope");
        let mut blob = vec![ENVELOPE_V1];
        blob.extend_from_slice(&nonce);
        blob.extend_from_slice(&ciphertext);
        conn.execute(
            "INSERT INTO secrets (key, value) VALUES ('legacy', ?1)",
            [&blob],
        )
        .expect("store the legacy envelope");
        assert_eq!(
            get_secret(&conn, "legacy")
                .expect("legacy decrypts")
                .as_deref(),
            Some(b"old-value".as_slice())
        );

        apply_m066_secret_binding(&conn).expect("rebind");
        let rebound: Vec<u8> = conn
            .query_row("SELECT value FROM secrets WHERE key = 'legacy'", [], |r| {
                r.get(0)
            })
            .expect("rebound blob");
        assert_eq!(rebound[0], ENVELOPE_V2);
        assert_eq!(
            get_secret(&conn, "legacy")
                .expect("rebound decrypts")
                .as_deref(),
            Some(b"old-value".as_slice())
        );
        clear_master_key_for_tests();
    }

    #[test]
    fn a_lost_key_file_is_not_replaced_until_the_user_saves_credentials() {
        let _key_guard = SECRETS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        clear_master_key_for_tests();
        let dir = crate::testkit::TempDir::new("spp-key-lost");
        let db_path = dir.path().join("supportos.db");
        let key_path = dir.path().join("secrets.key");
        {
            let mut conn = Connection::open(&db_path).expect("open");
            crate::bootstrap::apply_all(&mut conn).expect("first boot");
            set_secret(&conn, "webhook_secret", b"keep-me").expect("set");
            set_secret(&conn, "docs_api_key", b"old-key").expect("set");
        }
        std::fs::remove_file(&key_path).expect("lose the key");
        clear_master_key_for_tests();

        let mut conn = Connection::open(&db_path).expect("reopen");
        crate::bootstrap::apply_all(&mut conn).expect("the app starts without the key");
        assert!(
            !key_path.exists(),
            "no replacement key may be written at start"
        );
        assert!(secrets_key_missing(&conn), "Settings must show the notice");
        let unreadable = get_secret(&conn, "webhook_secret")
            .expect_err("stored secrets are unreadable without the key")
            .to_string();
        assert!(unreadable.contains("unavailable"), "{unreadable}");
        assert!(
            set_secret(&conn, "webhook_secret", b"background write").is_err(),
            "a background writer must not create a key"
        );
        assert!(!key_path.exists(), "still no key after the refused write");

        start_new_master_key_for_db(&conn).expect("start a new key");
        assert!(key_path.exists(), "the new key is written");
        assert!(!secrets_key_missing(&conn));
        assert_eq!(
            get_secret(&conn, "docs_api_key").expect("read"),
            None,
            "secrets of the previous key are discarded"
        );
        set_secret(&conn, "webhook_secret", b"new-value").expect("set with the new key");
        assert_eq!(
            get_secret(&conn, "webhook_secret")
                .expect("read")
                .as_deref(),
            Some(b"new-value".as_slice())
        );
        let recorded: i64 = conn
            .query_row(
                "SELECT COUNT(*) FROM application_errors WHERE level = 'warn' \
                 AND message LIKE '%new secrets master key%'",
                [],
                |r| r.get(0),
            )
            .expect("diagnostics events");
        assert_eq!(recorded, 1, "the new key is recorded in the event log");
        clear_master_key_for_tests();
    }

    #[test]
    fn a_restored_key_file_recovers_the_secrets_after_a_restart() {
        let _key_guard = SECRETS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        clear_master_key_for_tests();
        let dir = crate::testkit::TempDir::new("spp-key-back");
        let db_path = dir.path().join("supportos.db");
        let key_path = dir.path().join("secrets.key");
        let original = {
            let mut conn = Connection::open(&db_path).expect("open");
            crate::bootstrap::apply_all(&mut conn).expect("first boot");
            set_secret(&conn, "webhook_secret", b"keep-me").expect("set");
            std::fs::read(&key_path).expect("key")
        };
        std::fs::remove_file(&key_path).expect("lose the key");
        clear_master_key_for_tests();

        let mut conn = Connection::open(&db_path).expect("reopen");
        crate::bootstrap::apply_all(&mut conn).expect("start without the key");
        std::fs::write(&key_path, &original).expect("put the key back");
        let late = start_new_master_key_for_db(&conn)
            .expect_err("a running app must not replace a key file that is back")
            .to_string();
        assert!(late.contains("restart"), "{late}");

        clear_master_key_for_tests();
        crate::bootstrap::apply_all(&mut conn).expect("restart with the key back");
        assert!(!secrets_key_missing(&conn));
        assert_eq!(
            get_secret(&conn, "webhook_secret")
                .expect("read")
                .as_deref(),
            Some(b"keep-me".as_slice())
        );
        assert_eq!(
            std::fs::read(&key_path).expect("key"),
            original,
            "the restored key file is untouched"
        );
        clear_master_key_for_tests();
    }

    fn migrated_conn() -> Connection {
        let mut conn = Connection::open_in_memory().expect("in-memory connection");
        crate::db::ensure_migrations_table(&conn).expect("migrations table");
        crate::migrations::run_all(&mut conn).expect("migrations");
        conn
    }

    fn temp_key_path(tag: &str) -> std::path::PathBuf {
        std::env::temp_dir().join(format!(
            "spp-settings-test-{tag}-{}-{}",
            std::process::id(),
            jiff::Timestamp::now().as_millisecond()
        ))
    }

    #[test]
    fn vector_index_setting_migrates_the_legacy_qdrant_key() {
        let conn = migrated_conn();
        assert_eq!(
            get_string(&conn, VECTOR_INDEX_ENABLED_KEY).expect("read"),
            None,
            "a fresh database stores no value; the default applies"
        );
        apply_m064_vector_index_setting_key(&conn).expect("no-op on a fresh database");
        assert_eq!(
            get_string(&conn, VECTOR_INDEX_ENABLED_KEY).expect("read"),
            None
        );

        set_string(&conn, "qdrant_enabled", "false").expect("legacy value");
        apply_m064_vector_index_setting_key(&conn).expect("migration");
        assert!(
            !get_bool(&conn, VECTOR_INDEX_ENABLED_KEY, true).expect("read"),
            "the stored choice follows the renamed key"
        );
        assert_eq!(get_string(&conn, "qdrant_enabled").expect("read"), None);

        apply_m064_vector_index_setting_key(&conn).expect("migration is idempotent");
        assert!(!get_bool(&conn, VECTOR_INDEX_ENABLED_KEY, true).expect("read"));
    }

    #[test]
    fn vector_index_migration_never_overwrites_the_current_key() {
        let conn = migrated_conn();
        set_string(&conn, "qdrant_enabled", "false").expect("legacy value");
        set_string(&conn, VECTOR_INDEX_ENABLED_KEY, "true").expect("current value");
        apply_m064_vector_index_setting_key(&conn).expect("migration");
        assert!(get_bool(&conn, VECTOR_INDEX_ENABLED_KEY, false).expect("read"));
        assert_eq!(get_string(&conn, "qdrant_enabled").expect("read"), None);
    }

    #[test]
    fn secrets_envelope_lifecycle() {
        let _key_guard = SECRETS_TEST_LOCK.lock().unwrap_or_else(|p| p.into_inner());
        let conn = migrated_conn();

        clear_master_key_for_tests();
        assert!(set_secret(&conn, "webhook_secret", b"x").is_err());
        set_string(&conn, "webhook_secret", "legacy-plaintext").expect("seed plaintext");
        apply_m049_secret_envelope(&conn).expect("m049 skip");
        assert_eq!(
            get_string(&conn, "webhook_secret").expect("read"),
            Some("legacy-plaintext".into())
        );

        let key_path = temp_key_path("lifecycle");
        let _ = std::fs::remove_file(&key_path);
        init_master_key(&key_path).expect("init creates key");
        assert_eq!(std::fs::read(&key_path).expect("key file").len(), KEY_LEN);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt as _;
            let mode = std::fs::metadata(&key_path)
                .expect("key metadata")
                .permissions()
                .mode();
            assert_eq!(mode & 0o777, 0o600);
        }
        let _ = std::fs::remove_file(&key_path);

        set_secret(&conn, "webhook_secret", b"hs-secret-1").expect("set");
        assert_eq!(
            get_secret(&conn, "webhook_secret").expect("get").as_deref(),
            Some(b"hs-secret-1".as_slice())
        );
        let blob: Vec<u8> = conn
            .query_row(
                "SELECT value FROM secrets WHERE key = 'webhook_secret'",
                [],
                |r| r.get(0),
            )
            .expect("blob");
        assert!(blob.len() > 1 + NONCE_LEN);
        assert!(!blob.windows(10).any(|w| w == b"hs-secret-1"));

        assert!(get_secret(&conn, "nope").expect("get").is_none());
        assert!(has_secret(&conn, "webhook_secret").expect("has"));
        assert!(delete_secret(&conn, "webhook_secret").expect("delete"));
        assert!(!has_secret(&conn, "webhook_secret").expect("has"));
        assert!(get_secret(&conn, "webhook_secret").expect("get").is_none());

        set_master_key_for_tests([9u8; KEY_LEN]);
        set_secret(&conn, "imported", b"other-installation").expect("set under other key");
        set_master_key_for_tests([7u8; KEY_LEN]);
        assert!(get_secret(&conn, "imported").is_err());
        assert!(delete_secret(&conn, "imported").expect("cleanup"));

        conn.execute(
            "INSERT INTO secrets (key, value) VALUES ('corrupt', x'00ff')",
            [],
        )
        .expect("seed corrupt blob");
        assert!(get_secret(&conn, "corrupt").is_err());

        apply_m049_secret_envelope(&conn).expect("m049");
        assert_eq!(get_string(&conn, "webhook_secret").expect("read"), None);
        assert_eq!(
            get_secret(&conn, "webhook_secret").expect("get").as_deref(),
            Some(b"legacy-plaintext".as_slice())
        );
        apply_m049_secret_envelope(&conn).expect("m049 again");
        assert_eq!(
            get_secret(&conn, "webhook_secret").expect("get").as_deref(),
            Some(b"legacy-plaintext".as_slice())
        );

        clear_master_key_for_tests();
        init_master_key(&key_path).expect("init creates a new key");
        let _ = std::fs::remove_file(&key_path);
        set_secret(&conn, "reload-check", b"still-readable").expect("set");
        assert_eq!(
            get_secret(&conn, "reload-check").expect("get").as_deref(),
            Some(b"still-readable".as_slice())
        );

        let bad_path = temp_key_path("bad");
        std::fs::write(&bad_path, [0u8; 5]).expect("bad key file");
        clear_master_key_for_tests();
        assert!(init_master_key(&bad_path).is_err());
        assert_eq!(std::fs::read(&bad_path).expect("untouched").len(), 5);
        let _ = std::fs::remove_file(&bad_path);
    }
}
