#![cfg(feature = "mihomo")]

use std::{sync::Arc, sync::mpsc, time::Duration};
use velora::core::{Controller, Status};
use velora::mihomo::Mihomo;

#[test]
fn linked_core_restarts_after_stop_cancellation_and_controller_drop() {
    let (tx, rx) = mpsc::channel();
    let controller = || {
        let tx = tx.clone();
        Controller::new(Some(Arc::new(Mihomo)), move |status| {
            tx.send(status).unwrap();
        })
    };
    let next = || rx.recv_timeout(Duration::from_secs(10)).unwrap();
    let mut core = controller();
    assert_eq!(core.status(), Status::Stopped);
    let check_reader = || {
        let (sent, received) = mpsc::channel();
        std::thread::spawn(move || {
            let result = velora::mihomo::private_catalog_json(b"proxies: []", &mut [0; 128]);
            sent.send(result).unwrap();
        });
        assert_eq!(received.recv_timeout(Duration::from_secs(10)).unwrap(), -3);
    };
    check_reader();
    assert_eq!(core.status(), Status::Stopped);
    core.start();
    drop(core);
    assert_eq!(next(), Status::Starting);
    match next() {
        Status::Running => assert_eq!(next(), Status::Stopping),
        Status::Stopping => (),
        status => panic!("unexpected cancellation state: {status:?}"),
    }
    assert_eq!(next(), Status::Stopped);

    let mut core = controller();
    for _ in 0..5 {
        core.start();
        assert_eq!(next(), Status::Starting);
        assert_eq!(next(), Status::Running);
        core.stop();
        assert_eq!(next(), Status::Stopping);
        assert_eq!(next(), Status::Stopped);
    }
    core.start();
    assert_eq!(next(), Status::Starting);
    assert_eq!(next(), Status::Running);
    check_reader();
    assert_eq!(core.status(), Status::Running);
    #[cfg(feature = "local-proxy")]
    check_rejected_selections();
    drop(core);
    assert_eq!(next(), Status::Stopping);
    assert_eq!(next(), Status::Stopped);
}

#[cfg(feature = "local-proxy")]
fn check_rejected_selections() {
    use velora::mihomo::forwarding::{CheckResult, Event, LocalProxy};
    // No external names, no listener, no real catalog. Exercise startup errors
    // across the actual C archive and verify that the next worker can reserve it.
    for (input, port, expected) in [
        (r#"{"kind":"direct","params":{}}"#, 0, Event::Unsupported),
        (
            r#"{"kind":"direct","params":{}}"#,
            80,
            Event::PortUnavailable,
        ),
        (
            r#"{"kind":"http","params":{"port":{"scalar":["!!int","443"]},"server":{"scalar":["!!str","127.0.0.1"]},"tls":{"scalar":["!!bool","true"]}}}"#,
            65535,
            Event::ResolutionFailed,
        ),
    ] {
        let (tx, rx) = mpsc::channel();
        let mut task =
            LocalProxy::start(input.as_bytes(), port, move |event| tx.send(event).unwrap())
                .unwrap();
        let event = rx.recv_timeout(Duration::from_secs(5)).unwrap();
        assert_eq!(event, expected);
        // The startup failure has released the slot. No adapter can be dialed.
        let (tx, rx) = mpsc::channel();
        assert!(!task.check(0, |_| unreachable!()));
        assert!(task.check(1, move |result| tx.send(result).unwrap()));
        assert!(!task.check(2, |_| unreachable!()));
        task.abort_check();
        assert_eq!(
            rx.recv_timeout(Duration::from_secs(5)).unwrap(),
            CheckResult::Failed
        );
        assert!(!task.finish_check(2));
        assert!(task.finish_check(1));
        assert!(!task.finish_check(1));
        drop(task);
    }
}
