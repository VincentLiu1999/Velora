use std::sync::{Arc, mpsc};
use std::time::Duration;
use velora::core::{Controller, EmbeddedCore, Failure, Status};

enum Fixture {
    Normal,
    LateReady,
    UnexpectedExit,
    Error(Failure),
}

impl EmbeddedCore for Fixture {
    fn run(&self, ready: &dyn Fn(), stop: mpsc::Receiver<()>) -> Result<(), Failure> {
        match self {
            Self::Normal => {
                ready();
                ready();
                stop.recv().unwrap();
            }
            Self::LateReady => {
                stop.recv().unwrap();
                ready();
            }
            Self::UnexpectedExit => ready(),
            Self::Error(reason) => return Err(*reason),
        }
        Ok(())
    }
}

fn fixture(backend: Fixture) -> (Controller, mpsc::Receiver<Status>) {
    let (tx, events) = mpsc::channel();
    let core = Controller::new(Some(Arc::new(backend)), move |event| {
        let _ = tx.send(event);
    });
    (core, events)
}

fn expect(events: &mpsc::Receiver<Status>, status: Status) {
    assert_eq!(events.recv_timeout(Duration::from_secs(3)), Ok(status));
}

#[test]
fn absent_library_never_starts_or_emits_sample_events() {
    let mut core = Controller::new(None, |_| panic!("Unexpected state change"));
    core.start();
    core.stop();
    assert_eq!(core.status(), Status::Unavailable);
}

#[test]
fn sessions_require_explicit_start_and_ignore_duplicate_actions() {
    let (mut core, events) = fixture(Fixture::Normal);
    assert_eq!(core.status(), Status::Stopped);
    assert!(events.try_recv().is_err());
    for _ in 0..3 {
        core.start();
        core.start();
        expect(&events, Status::Starting);
        expect(&events, Status::Running);
        core.stop();
        core.stop();
        expect(&events, Status::Stopping);
        expect(&events, Status::Stopped);
        assert_eq!(core.status(), Status::Stopped);
    }
}

#[test]
fn cancelling_startup_discards_late_readiness() {
    let (mut core, events) = fixture(Fixture::LateReady);
    core.start();
    expect(&events, Status::Starting);
    core.stop();
    expect(&events, Status::Stopping);
    expect(&events, Status::Stopped);
}

#[test]
fn dropping_controller_reclaims_the_session() {
    let (mut core, events) = fixture(Fixture::Normal);
    core.start();
    expect(&events, Status::Starting);
    expect(&events, Status::Running);
    drop(core);
    assert_eq!(
        events.into_iter().collect::<Vec<_>>(),
        [Status::Stopping, Status::Stopped]
    );
}

#[test]
fn unrequested_return_is_not_a_successful_stop() {
    let (mut core, events) = fixture(Fixture::UnexpectedExit);
    core.start();
    expect(&events, Status::Starting);
    expect(&events, Status::Running);
    expect(&events, Status::Failed(Failure::UnexpectedExit));
}

#[test]
fn invalid_configuration_is_not_reported_as_running() {
    let (mut core, events) = fixture(Fixture::Error(Failure::InvalidConfiguration));
    core.start();
    expect(&events, Status::Starting);
    expect(&events, Status::Failed(Failure::InvalidConfiguration));
}

#[test]
fn policy_denial_blocks_all_restarts_in_this_session() {
    let (mut core, events) = fixture(Fixture::Error(Failure::PolicyDenied));
    core.start();
    expect(&events, Status::Starting);
    expect(&events, Status::Failed(Failure::PolicyDenied));
    core.start();
    core.stop();
    assert!(events.try_recv().is_err());
    assert_eq!(core.status(), Status::Failed(Failure::PolicyDenied));
}
