//! A single cancellable worker. This ABI is absent from preview builds.
use std::thread::{self, JoinHandle};

unsafe extern "C" {
    fn VeloraForwardReserve() -> i32;
    fn VeloraForwardOpen(id: i32, input: *const u8, size: i32, port: i32) -> i32;
    fn VeloraForwardWait(id: i32) -> i32;
    fn VeloraForwardCheck(id: i32, serial: i32) -> i32;
    fn VeloraForwardAbortCheck(id: i32, serial: i32);
    fn VeloraForwardCancel(id: i32);
    fn VeloraForwardRelease(id: i32);
}

#[derive(Debug, PartialEq, Eq)]
pub enum Event {
    Listening(u16),
    Stopped,
    Unsupported,
    ResolutionFailed,
    PortUnavailable,
    Failed,
}

#[derive(Debug, PartialEq, Eq)]
pub enum CheckResult {
    Passed,
    Timeout,
    Connection,
    Tls,
    Response,
    Failed,
    Cancelled,
}

impl From<i32> for CheckResult {
    fn from(code: i32) -> Self {
        match code {
            1 => Self::Passed,
            -1 => Self::Timeout,
            -2 => Self::Connection,
            -3 => Self::Tls,
            -4 => Self::Response,
            -6 => Self::Cancelled,
            _ => Self::Failed,
        }
    }
}

struct Lease(i32);

impl Drop for Lease {
    fn drop(&mut self) {
        // SAFETY: the worker (or an unspawned closure) owns this unique reservation.
        unsafe { VeloraForwardRelease(self.0) };
    }
}

pub struct LocalProxy {
    id: i32,
    worker: Option<JoinHandle<()>>,
    check: Option<(i32, JoinHandle<()>)>,
}

impl LocalProxy {
    /// An empty port preference is represented by zero, never a fallback on bind failure.
    /// `input` contains only the node kind and its tagged parameters. `notify`
    /// must only enqueue events and never block on the UI or core worker.
    pub fn start(
        input: impl AsRef<[u8]> + Send + 'static,
        port: u16,
        notify: impl Fn(Event) + Send + 'static,
    ) -> Option<Self> {
        super::initialize_runtime();
        // SAFETY: no arguments or foreign pointers. The core grants at most one lease.
        let id = unsafe { VeloraForwardReserve() };
        if id <= 0 {
            return None;
        }
        let lease = Lease(id);
        let worker = thread::Builder::new()
            .name("velora-proxy".into())
            .spawn(move || {
                let bytes = input.as_ref();
                let code = if (1..=65536).contains(&bytes.len()) {
                    // SAFETY: Go copies this bounded slice before the synchronous call returns.
                    unsafe {
                        VeloraForwardOpen(id, bytes.as_ptr(), bytes.len() as i32, port.into())
                    }
                } else {
                    -1
                };
                drop(input);
                let terminal = match code {
                    1..=65535 if port == 0 || code == i32::from(port) => {
                        notify(Event::Listening(code as u16));
                        // SAFETY: this worker retains the lease until the listener drains.
                        if unsafe { VeloraForwardWait(id) } == 0 {
                            Event::Stopped
                        } else {
                            Event::Failed
                        }
                    }
                    -1 => Event::Unsupported,
                    -2 => Event::ResolutionFailed,
                    -4 => Event::PortUnavailable,
                    _ => Event::Failed,
                };
                drop(lease);
                notify(terminal);
            })
            .ok()?;
        Some(Self {
            id,
            worker: Some(worker),
            check: None,
        })
    }

    /// Start one explicit check. Consume its queued result with `finish_check`
    /// before starting another. Serials must increase, even after cancellation.
    pub fn check(
        &mut self,
        serial: i32,
        notify: impl FnOnce(CheckResult) + Send + 'static,
    ) -> bool {
        if self.check.is_some() || serial <= 0 {
            return false;
        }
        let id = self.id;
        let Ok(handle) = thread::Builder::new()
            .name("velora-check".into())
            .spawn(move || {
                // SAFETY: no pointers. Go validates the reservation and drains
                // an in-flight request before releasing the adapter.
                let code = unsafe { VeloraForwardCheck(id, serial) };
                notify(code.into());
            })
        else {
            return false;
        };
        self.check = Some((serial, handle));
        true
    }

    pub fn abort_check(&self) {
        if let Some((serial, _)) = &self.check {
            // SAFETY: signal only this check; cancellation never closes the listener.
            unsafe { VeloraForwardAbortCheck(self.id, *serial) };
        }
    }

    pub fn finish_check(&mut self, serial: i32) -> bool {
        if self.check.as_ref().is_some_and(|(id, _)| *id == serial)
            && let Some((_, handle)) = self.check.take()
        {
            return handle.join().is_ok();
        }
        false
    }

    pub fn cancel(&self) {
        // SAFETY: cancellation only signals the matching live reservation, even after release.
        unsafe { VeloraForwardCancel(self.id) };
    }
}

impl Drop for LocalProxy {
    fn drop(&mut self) {
        self.cancel();
        if let Some((_, handle)) = self.check.take() {
            let _ = handle.join();
        }
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
