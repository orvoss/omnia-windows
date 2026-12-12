//! The session's background tasks, so signing out (or dropping the session) stops every one of them, including the
//! ones a task starts later (the sync watcher's delayed restarts).

use std::future::Future;
use std::sync::Mutex;

use tokio::task::JoinHandle;

#[derive(Default)]
pub(super) struct Tasks {
    /// `None` once [`Tasks::abort_all`] has run: nothing new starts after that.
    running: Mutex<Option<Vec<JoinHandle<()>>>>,
}

impl Tasks {
    pub(super) fn new() -> Self {
        Tasks { running: Mutex::new(Some(Vec::new())) }
    }

    /// Runs `fut` until it ends or the tasks are aborted. Finished tasks are let go here, so tasks started over and
    /// over (each sync retry) don't pile up. After [`Tasks::abort_all`] it's not started at all.
    pub(super) fn spawn(&self, fut: impl Future<Output = ()> + Send + 'static) {
        let mut running = self.running.lock().unwrap_or_else(|e| e.into_inner());
        let Some(handles) = running.as_mut() else { return };
        handles.retain(|h| !h.is_finished());
        handles.push(tokio::spawn(fut));
    }

    /// Stops every task, for good.
    pub(super) fn abort_all(&self) {
        let handles = self.running.lock().unwrap_or_else(|e| e.into_inner()).take();
        for handle in handles.into_iter().flatten() {
            handle.abort();
        }
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.running.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map_or(0, Vec::len)
    }
}

impl Drop for Tasks {
    fn drop(&mut self) {
        self.abort_all();
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::time::Duration;

    use super::*;

    #[tokio::test]
    async fn aborting_stops_waiting_tasks_and_refuses_new_ones() {
        let tasks = Arc::new(Tasks::new());
        let restarted = Arc::new(AtomicBool::new(false));
        // Like the sync watcher: a task that starts a delayed retry of its own.
        let (inner, flag) = (tasks.clone(), restarted.clone());
        tasks.spawn(async move {
            inner.spawn(async move {
                tokio::time::sleep(Duration::from_millis(200)).await;
                flag.store(true, Ordering::SeqCst);
            });
        });
        tokio::time::sleep(Duration::from_millis(20)).await;
        tasks.abort_all();
        tokio::time::sleep(Duration::from_millis(400)).await;
        assert!(!restarted.load(Ordering::SeqCst), "a retry started before signing out ran after it");

        let late = Arc::new(AtomicBool::new(false));
        let flag = late.clone();
        tasks.spawn(async move { flag.store(true, Ordering::SeqCst) });
        tokio::time::sleep(Duration::from_millis(20)).await;
        assert!(!late.load(Ordering::SeqCst), "a task started after signing out ran");
    }

    #[tokio::test]
    async fn finished_tasks_are_let_go() {
        let tasks = Tasks::new();
        for _ in 0..50 {
            tasks.spawn(async {});
            tokio::task::yield_now().await;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
        tasks.spawn(async {});
        assert!(tasks.len() < 5, "{} handles kept", tasks.len());
    }
}
