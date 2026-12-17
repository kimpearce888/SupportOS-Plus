use std::thread::JoinHandle;

pub(crate) struct BgTask<T> {
    handle: Option<JoinHandle<T>>,
    label: &'static str,
}

impl<T> Default for BgTask<T> {
    fn default() -> Self {
        Self {
            handle: None,
            label: "",
        }
    }
}

impl<T: Send + 'static> BgTask<T> {
    pub(crate) fn new() -> Self {
        Self::default()
    }

    pub(crate) fn is_running(&self) -> bool {
        self.handle.as_ref().is_some_and(|h| !h.is_finished())
    }

    pub(crate) fn label(&self) -> &'static str {
        self.label
    }

    pub(crate) fn start(
        &mut self,
        label: &'static str,
        job: impl FnOnce() -> T + Send + 'static,
    ) -> bool {
        if self.is_running() {
            return false;
        }
        match std::thread::Builder::new()
            .name("spp-page-task".to_string())
            .spawn(job)
        {
            Ok(handle) => {
                self.handle = Some(handle);
                self.label = label;
                true
            }
            Err(e) => {
                tracing::error!(error = %e, task = label, "a background task could not be started");
                false
            }
        }
    }

    pub(crate) fn take_finished(&mut self) -> Option<T> {
        if !self.handle.as_ref().is_some_and(|h| h.is_finished()) {
            return None;
        }
        let handle = self.handle.take()?;
        match handle.join() {
            Ok(value) => Some(value),
            Err(_) => {
                tracing::error!(task = self.label, "a background task panicked");
                None
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn wait(&mut self) -> Option<T> {
        self.handle.take()?.join().ok()
    }
}
