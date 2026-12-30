//! The C ABI is deliberately limited to one offline session. No pointers cross it.

use crate::core::{EmbeddedCore, Failure};
use std::sync::{Once, mpsc};

unsafe extern "C" {
    fn _rt0_amd64_windows_lib();
    fn VeloraMihomoStart() -> i32;
    fn VeloraMihomoStop() -> i32;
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
        // MSVC does not execute MinGW's .ctors. Initialize the static Go runtime
        // once on the first explicit request, never during application launch.
        static RUNTIME: Once = Once::new();
        // SAFETY: the pinned Windows x64 archive supplies this single constructor.
        RUNTIME.call_once(|| unsafe { _rt0_amd64_windows_lib() });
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
