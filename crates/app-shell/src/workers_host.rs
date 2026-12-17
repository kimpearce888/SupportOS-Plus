use std::path::PathBuf;
use std::sync::Arc;

use spp_core::db::DbHandle;
use spp_core::event_bus::EventBus;
use spp_core::helpscout::HelpScoutProvider;
use spp_core::sync_engine::SyncEngine;
use spp_core::workers::WorkerManager;

const WORKER_THREADS: usize = 2;

const STARTUP_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(30);
const SHUTDOWN_TIMEOUT: std::time::Duration = std::time::Duration::from_secs(5);

pub struct WorkersHost {
    manager: Arc<WorkerManager>,
    runtime_handle: tokio::runtime::Handle,
    shutdown: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
    finished: std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
    restart_task: std::sync::Mutex<Option<tokio::task::JoinHandle<()>>>,
    restart_gate: Arc<tokio::sync::Mutex<()>>,
}

impl WorkersHost {
    pub fn start(
        db: DbHandle,
        engine: Option<Arc<SyncEngine>>,
        provider: Arc<dyn HelpScoutProvider>,
        bus: EventBus,
        data_dir: PathBuf,
        vector_index: Option<Arc<spp_core::vectorstore_sqlitevec::VectorIndex>>,
    ) -> spp_core::error::Result<Self> {
        let (ready_tx, ready_rx) =
            std::sync::mpsc::channel::<(Arc<WorkerManager>, tokio::runtime::Handle)>();
        let (shutdown_tx, shutdown_rx) = tokio::sync::oneshot::channel::<()>();
        let (finished_tx, finished_rx) = std::sync::mpsc::channel::<()>();
        let thread = std::thread::Builder::new()
            .name("spp-workers".to_string())
            .spawn(move || {
                let run = move || {
                    let runtime = match tokio::runtime::Builder::new_multi_thread()
                        .worker_threads(WORKER_THREADS)
                        .thread_name("spp-worker")
                        .enable_all()
                        .build()
                    {
                        Ok(runtime) => runtime,
                        Err(e) => {
                            tracing::error!(error = %e, "failed to build the background worker runtime");
                            return;
                        }
                    };
                    let runtime_handle = runtime.handle().clone();
                    runtime.block_on(async move {
                        let manager = spp_core::workers::start_workers(
                            db,
                            engine,
                            provider,
                            bus,
                            data_dir,
                            vector_index,
                        );
                        let _ = ready_tx.send((manager.clone(), runtime_handle));
                        let _ = shutdown_rx.await;
                        manager.stop();
                    });
                };
                run();
                if finished_tx.send(()).is_err() {
                    tracing::debug!("the worker host was dropped before its thread finished");
                }
            })
            .map_err(|e| {
                spp_core::error::Error::Config(format!(
                    "failed to spawn the background worker thread: {e}"
                ))
            })?;
        let (manager, runtime_handle) = match ready_rx.recv_timeout(STARTUP_TIMEOUT) {
            Ok(pair) => pair,
            Err(_) => {
                drop(shutdown_tx);
                join_within(thread, &std::sync::Mutex::new(finished_rx), STARTUP_TIMEOUT);
                return Err(spp_core::error::Error::Config(
                    "background workers failed to start (see log for details)".to_string(),
                ));
            }
        };
        Ok(Self {
            manager,
            runtime_handle,
            shutdown: Some(shutdown_tx),
            thread: Some(thread),
            finished: std::sync::Mutex::new(finished_rx),
            restart_task: std::sync::Mutex::new(None),
            restart_gate: Arc::new(tokio::sync::Mutex::new(())),
        })
    }

    #[cfg(test)]
    pub fn manager(&self) -> &Arc<WorkerManager> {
        &self.manager
    }

    pub(crate) fn restart(&self) {
        let mut slot = self.restart_task.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(prev) = slot.take()
            && prev.is_finished()
            && let Err(join_err) = self.runtime_handle.block_on(prev)
        {
            tracing::error!(error = %join_err, "background worker restart task panicked");
        }
        let gate = Arc::clone(&self.restart_gate);
        let manager = Arc::clone(&self.manager);
        let task = self.runtime_handle.spawn(async move {
            let _guard = gate.lock().await;
            manager.stop();
            manager.start();
        });
        *slot = Some(task);
    }

    pub(crate) fn pause(&self) {
        let mut slot = self.restart_task.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(task) = slot.take() {
            task.abort();
        }
        self.manager.stop();
    }
}

fn join_within(
    thread: std::thread::JoinHandle<()>,
    finished: &std::sync::Mutex<std::sync::mpsc::Receiver<()>>,
    limit: std::time::Duration,
) -> bool {
    let finished = finished.lock().unwrap_or_else(|p| p.into_inner());
    match finished.recv_timeout(limit) {
        Ok(()) | Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
            let _ = thread.join();
            true
        }
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
            tracing::warn!(
                limit_ms = limit.as_millis() as u64,
                "the background worker thread did not stop in time and is left to finish on its own"
            );
            false
        }
    }
}

impl Drop for WorkersHost {
    fn drop(&mut self) {
        if let Some(task) = self
            .restart_task
            .lock()
            .unwrap_or_else(|p| p.into_inner())
            .take()
        {
            task.abort();
        }
        if let Some(shutdown) = self.shutdown.take() {
            let _ = shutdown.send(());
        }
        if let Some(thread) = self.thread.take() {
            join_within(thread, &self.finished, SHUTDOWN_TIMEOUT);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_data_dir(label: &str) -> crate::testsupport::TempDir {
        crate::testsupport::TempDir::new(&format!("spp-workers-host-{label}"))
    }

    fn start_host(db: DbHandle, dir: &crate::testsupport::TempDir) -> WorkersHost {
        WorkersHost::start(
            db,
            None,
            Arc::new(spp_core::helpscout::EmptyHelpScoutProvider::new()),
            EventBus::default(),
            dir.path().to_path_buf(),
            None,
        )
        .expect("worker host starts")
    }

    #[test]
    fn host_starts_the_manager_and_drops_stop_it() {
        let db = crate::testsupport::empty_db();
        let scratch = temp_data_dir("boot");
        let host = start_host(db, &scratch);
        assert!(
            host.manager().is_running(),
            "the manager must report running right after host start"
        );
        let manager = Arc::clone(host.manager());
        drop(host);
        assert!(
            !manager.is_running(),
            "dropping the host must stop the manager"
        );
    }

    #[test]
    fn restart_rearms_the_timers() {
        let db = crate::testsupport::empty_db();
        let scratch = temp_data_dir("boot");
        let host = start_host(db, &scratch);
        host.restart();
        assert!(
            host.manager().is_running(),
            "restart must leave the manager running (timers re-armed)"
        );
    }

    #[test]
    fn join_within_gives_up_when_the_thread_outlives_the_limit() {
        let (finished_tx, finished_rx) = std::sync::mpsc::channel::<()>();
        let (release_tx, release_rx) = std::sync::mpsc::channel::<()>();
        let thread = std::thread::spawn(move || {
            let _ = release_rx.recv();
            let _ = finished_tx.send(());
        });
        let started = std::time::Instant::now();
        let stopped = join_within(
            thread,
            &std::sync::Mutex::new(finished_rx),
            std::time::Duration::from_millis(200),
        );
        let waited = started.elapsed();
        drop(release_tx);
        assert!(
            !stopped,
            "a thread that is still busy must not be reported as stopped"
        );
        assert!(
            waited >= std::time::Duration::from_millis(200)
                && waited < std::time::Duration::from_secs(5),
            "the wait must end at the limit, not at the thread's own pace (waited {waited:?})"
        );
    }

    #[test]
    fn join_within_returns_once_the_thread_has_finished() {
        let (finished_tx, finished_rx) = std::sync::mpsc::channel::<()>();
        let thread = std::thread::spawn(move || {
            let _ = finished_tx.send(());
        });
        assert!(
            join_within(
                thread,
                &std::sync::Mutex::new(finished_rx),
                std::time::Duration::from_secs(5)
            ),
            "a thread that finished within the limit must be reported as stopped"
        );
    }
}
