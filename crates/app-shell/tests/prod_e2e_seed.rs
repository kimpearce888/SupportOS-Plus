//! Seeds Help Scout credentials into a real data directory through the
//! product's own storage path (envelope encryption, secrets.key handling),
//! so the packaged release binary can be exercised end to end against a
//! local Help Scout mock.
//!
//! Never runs in CI: it is `#[ignore]`-gated and requires SPP_SEED_DATA_DIR.
//!
//!   cargo test -p supportos-plus-app-shell --test prod_e2e_seed -- --ignored
//!       (with SPP_SEED_DATA_DIR pointing at the directory the packaged
//!        binary will use via SPP_DATA_DIR)

use std::path::PathBuf;

#[test]
#[ignore = "product-level e2e helper: run manually with SPP_SEED_DATA_DIR set"]
fn seed_real_binary_credentials() {
    let dir = std::env::var("SPP_SEED_DATA_DIR").unwrap_or_default();
    assert!(
        !dir.is_empty(),
        "SPP_SEED_DATA_DIR must point at the data directory the packaged binary will use"
    );
    let dir = PathBuf::from(dir);
    std::fs::create_dir_all(&dir).expect("create the data directory");
    let db = spp_shell::open_db(&dir.join("supportos-plus.db"))
        .expect("open the database (migrations applied)");
    db.with_write(|conn| {
        spp_core::settings::start_new_master_key_for_db(conn)?;
        spp_core::helpscout_real::HsCredentials::store_in_envelope(
            conn,
            "e2e-client-id",
            "e2e-client-secret",
            "e2e-webhook-secret",
            "",
        )
    })
    .expect("store credentials through the real envelope path");
    println!(
        "seeded credentials into {} (secrets.key + envelope)",
        dir.display()
    );
}
