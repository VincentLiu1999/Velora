//! Lifecycle of a single, explicitly started in-process core.

use std::sync::{Arc, Mutex, mpsc};
use std::thread::{self, JoinHandle};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failure {
    InvalidConfiguration,
    PolicyDenied,
    UnexpectedExit,
    Internal,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Status {
    Unavailable,
    Stopped,
    Starting,
    Running,
    Stopping,
    Failed(Failure),
}

/// Run one session on a worker. Signal readiness only after initialization.
/// Honor cancellation during startup and operation, and release all resources
/// before returning. Neither a timer nor a successful spawn implies readiness.
pub trait EmbeddedCore: Send + Sync + 'static {
    fn run(&self, ready: &dyn Fn(), stop: mpsc::Receiver<()>) -> Result<(), Failure>;
}

struct State {
    status: Status,
    notify: Box<dyn Fn(Status) + Send>,
}

impl State {
    fn publish(&mut self, status: Status) {
        self.status = status;
        (self.notify)(status);
    }
}

struct Session {
    stop: mpsc::SyncSender<()>,
    worker: JoinHandle<()>,
}

pub struct Controller {
    backend: Option<Arc<dyn EmbeddedCore>>,
    state: Arc<Mutex<State>>,
    session: Option<Session>,
}

impl Controller {
    /// Notifications are serialized with transitions. Only enqueue the update;
    /// do not block or call back into this controller from `notify`.
    pub fn new(
        backend: Option<Arc<dyn EmbeddedCore>>,
        notify: impl Fn(Status) + Send + 'static,
    ) -> Self {
        let status = if backend.is_some() {
            Status::Stopped
        } else {
            Status::Unavailable
        };
        Self {
            backend,
            state: Arc::new(Mutex::new(State {
                status,
                notify: Box::new(notify),
            })),
            session: None,
        }
    }

    pub fn status(&self) -> Status {
        self.state.lock().unwrap().status
    }

    pub fn start(&mut self) {
        let Some(backend) = self.backend.clone() else {
            return;
        };
        match self.status() {
            Status::Stopped
            | Status::Failed(
                Failure::Internal | Failure::UnexpectedExit | Failure::InvalidConfiguration,
            ) => (),
            _ => return,
        }
        self.join();
        self.state.lock().unwrap().publish(Status::Starting);
        let state = self.state.clone();
        let (stop, request) = mpsc::sync_channel(1);
        let worker = thread::Builder::new()
            .name("velora-core".into())
            .spawn(move || {
                let ready = || {
                    let mut state = state.lock().unwrap();
                    if state.status == Status::Starting {
                        state.publish(Status::Running);
                    }
                };
                let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    backend.run(&ready, request)
                }))
                .unwrap_or(Err(Failure::Internal));
                let mut state = state.lock().unwrap();
                let status = match result {
                    Err(reason) => Status::Failed(reason),
                    Ok(()) if state.status == Status::Stopping => Status::Stopped,
                    Ok(()) => Status::Failed(Failure::UnexpectedExit),
                };
                state.publish(status);
            });
        match worker {
            Ok(worker) => self.session = Some(Session { stop, worker }),
            Err(_) => self
                .state
                .lock()
                .unwrap()
                .publish(Status::Failed(Failure::Internal)),
        }
    }

    pub fn stop(&self) {
        let mut state = self.state.lock().unwrap();
        if let Some(session) = &self.session
            && matches!(state.status, Status::Starting | Status::Running)
        {
            state.publish(Status::Stopping);
            let _ = session.stop.try_send(());
        }
    }

    fn join(&mut self) {
        if let Some(session) = self.session.take() {
            let _ = session.worker.join();
        }
    }
}

impl Drop for Controller {
    fn drop(&mut self) {
        self.stop();
        self.join();
    }
}
