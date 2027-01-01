use super::*;

fn temp_db() -> (crate::db::DbHandle, crate::testkit::TempDir) {
    let dir = crate::testkit::TempDir::new("spp-workers-auto");
    let mut conn = crate::db::open(&dir.join("workers.db")).expect("open db");
    crate::bootstrap::apply_all(&mut conn).expect("migrations");
    (crate::db::DbHandle::new(conn), dir)
}

#[test]
fn auto_sync_skips_the_empty_provider_and_stamps_nothing() {
    let (db, _scratch) = temp_db();
    db.with_write(|conn| crate::sync_engine::set_state(conn, "LIVE"));
    let engine = Arc::new(crate::sync_engine::SyncEngine::new(
        db.clone(),
        Arc::new(crate::helpscout::EmptyHelpScoutProvider::new()),
    ));
    let rt = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .expect("runtime");
    let _enter = rt.enter();
    let manager = start_workers(
        db.clone(),
        Some(engine),
        Arc::new(crate::helpscout::EmptyHelpScoutProvider::new()),
        crate::event_bus::EventBus::default(),
        std::env::temp_dir(),
        None,
    );
    rt.block_on(manager.auto_sync());

    let (state, runs, checkpoints) = db.with_read(|conn| {
        (
            crate::sync_engine::get_state(conn),
            conn.query_row("SELECT COUNT(*) FROM sync_runs", [], |r| r.get::<_, i64>(0))
                .unwrap_or(0),
            conn.query_row(
                "SELECT COUNT(*) FROM sync_checkpoints WHERE status = 'ok'",
                [],
                |r| r.get::<_, i64>(0),
            )
            .unwrap_or(0),
        )
    });
    assert_eq!(state, "LIVE", "the timer must not touch the state");
    assert_eq!(runs, 0, "the timer must not start a run");
    assert_eq!(checkpoints, 0, "the timer must not stamp watermarks");
    manager.stop();
}

#[test]
fn adaptive_busy_signal_ignores_reference_table_churn() {
    let result = |resource: &str, processed: i64| crate::sync_engine::ResourceSyncResult {
        resource: resource.into(),
        processed,
        failed: 0,
        error: None,
    };
    let reference_churn = vec![
        result("mailboxes", 2),
        result("tags", 6),
        result("teams", 1),
        result("users", 2),
        result("folders", 3),
    ];
    assert_eq!(
        WorkerManager::fresh_activity(&reference_churn),
        0,
        "re-reading unchanged reference tables must not hold the loop at the busy cadence"
    );
    let with_activity = vec![
        result("mailboxes", 2),
        result("conversations", 4),
        result("customers", 1),
    ];
    assert_eq!(
        WorkerManager::fresh_activity(&with_activity),
        5,
        "new conversation/customer activity keeps the loop busy"
    );
}
