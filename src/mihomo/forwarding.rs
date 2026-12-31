//! A single cancellable worker. This ABI is absent from preview builds.
use std::thread::{self, JoinHandle};

unsafe extern "C" {
    fn VeloraForwardReserve() -> i32;
    fn VeloraForwardOpen(id: i32, input: *const u8, size: i32, port: i32) -> i32;
    fn VeloraForwardWait(id: i32) -> i32;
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
        })
    }

    pub fn cancel(&self) {
        // SAFETY: cancellation only signals the matching live reservation, even after release.
        unsafe { VeloraForwardCancel(self.id) };
    }
}

impl Drop for LocalProxy {
    fn drop(&mut self) {
        self.cancel();
        if let Some(worker) = self.worker.take() {
            let _ = worker.join();
        }
    }
}
