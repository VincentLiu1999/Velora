//! Static Go runtime for the fixed offline session and independent catalog reader.

use crate::core::{EmbeddedCore, Failure};
use std::sync::{Once, mpsc};

#[cfg(feature = "local-proxy")]
pub mod forwarding;

unsafe extern "C" {
    fn _rt0_amd64_windows_lib();
    fn VeloraMihomoStart() -> i32;
    fn VeloraMihomoStop() -> i32;
    fn VeloraProfile(data: *const u8, len: i32, output: *mut u8, capacity: i32) -> i32;
    fn VeloraSubscription(data: *const u8, len: i32, output: *mut u8, capacity: i32) -> i32;
}

fn initialize_runtime() {
    // MSVC does not execute MinGW's .ctors. Either worker may enter Go first.
    static RUNTIME: Once = Once::new();
    // SAFETY: the pinned Windows x64 archive supplies this single constructor.
    RUNTIME.call_once(|| unsafe { _rt0_amd64_windows_lib() });
}

/// Read private inline nodes without starting a core session. Positive results
/// count JSON bytes including credentials; never log or display the buffer.
pub fn private_catalog_json(bytes: &[u8], output: &mut [u8]) -> i32 {
    read_catalog(bytes, output, VeloraProfile)
}

/// Fetch a user-requested HTTPS subscription on a worker, not the UI thread.
/// The same private buffer contract as `private_catalog_json` applies.
pub fn private_subscription_json(link: &str, output: &mut [u8]) -> i32 {
    read_catalog(link.as_bytes(), output, VeloraSubscription)
}

fn read_catalog(
    bytes: &[u8],
    output: &mut [u8],
    reader: unsafe extern "C" fn(*const u8, i32, *mut u8, i32) -> i32,
) -> i32 {
    let (Ok(len), Ok(capacity)) = (bytes.len().try_into(), output.len().try_into()) else {
        return -2;
    };
    initialize_runtime();
    // SAFETY: both buffers are live and disjoint for this synchronous call.
    // The adapter bounds the copy and retains no pointers.
    unsafe { reader(bytes.as_ptr(), len, output.as_mut_ptr(), capacity) }
}

pub struct Mihomo;

fn result(code: i32) -> Result<(), Failure> {
    match code {
        0 => Ok(()),
        1 => Err(Failure::InvalidConfiguration),
        3 => Err(Failure::UnexpectedExit),
        _ => Err(Failure::Internal),
    }
}

struct Session;

impl Drop for Session {
    fn drop(&mut self) {
        // SAFETY: only a successful start creates a guard. Also clean up if ready panics.
        unsafe { VeloraMihomoStop() };
    }
}

impl EmbeddedCore for Mihomo {
    fn run(&self, ready: &dyn Fn(), stop: mpsc::Receiver<()>) -> Result<(), Failure> {
        if !matches!(stop.try_recv(), Err(mpsc::TryRecvError::Empty)) {
            return Ok(());
        }
        initialize_runtime();
        // SAFETY: the adapter serializes its process-global state and takes no arguments.
        result(unsafe { VeloraMihomoStart() })?;
        let session = Session;
        if matches!(stop.try_recv(), Err(mpsc::TryRecvError::Empty)) {
            ready();
            let _ = stop.recv();
        }
        std::mem::forget(session);
        // SAFETY: this worker owns the only successful session and consumes it here.
        result(unsafe { VeloraMihomoStop() })
    }
}
