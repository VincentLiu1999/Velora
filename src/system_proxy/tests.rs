use super::*;
use crate::profile_windows::tests::Scratch;
use std::{fs, path::PathBuf};

const ENDPOINT: Endpoint = Endpoint {
    generation: 1,
    port: 23456,
};

#[derive(Default)]
enum Fault {
    #[default]
    None,
    AnotherWriter,
    LostReply,
    Partial,
    Stopped,
    StopAfterWrite,
    ChangedAfterWrite,
    ReadFailureAfterWrite,
}

#[derive(Default)]
enum NotifyFault {
    #[default]
    None,
    ChangeFailed,
    RefreshFailed,
    Replaced,
    EndpointLost,
}

struct Fixture {
    _directory: Scratch,
    path: PathBuf,
    manual: Manual,
    endpoint: Option<Endpoint>,
    unrelated: [u8; 4], // Bypass list, PAC, auto-discovery and WinHTTP revisions.
    writes: usize,
    unreadable: bool,
    fault: Fault,
    notification: NotifyFault,
    notifications: Vec<(&'static str, usize)>,
}

impl Fixture {
    fn new() -> Self {
        let directory = Scratch::new();
        Self {
            path: directory.0.join("recovery.dat"),
            _directory: directory,
            manual: Manual {
                enabled: Some(true),
                server: Some("HTTPS=Example.invalid:1234;http=other.invalid:5678".into()),
            },
            endpoint: Some(ENDPOINT),
            unrelated: [1; 4],
            writes: 0,
            unreadable: false,
            fault: Fault::None,
            notification: NotifyFault::None,
            notifications: Vec::new(),
        }
    }
}

impl Backend for Fixture {
    fn verified(&self) -> Option<Endpoint> {
        self.endpoint
    }
    fn read(&self) -> Result<Manual, Error> {
        if self.unreadable {
            return Err(Error::Uncertain);
        }
        Ok(self.manual.clone())
    }

    fn settings_changed(&mut self) -> Result<(), Error> {
        assert!(Record::read(&self.path)?.is_some());
        self.notifications.push(("changed", self.writes));
        if matches!(self.notification, NotifyFault::ChangeFailed) {
            self.notification = NotifyFault::None;
            return Err(Error::Notification);
        }
        Ok(())
    }

    fn refresh(&mut self) -> Result<(), Error> {
        assert!(Record::read(&self.path)?.is_some());
        self.notifications.push(("refresh", self.writes));
        match std::mem::take(&mut self.notification) {
            NotifyFault::RefreshFailed => return Err(Error::Notification),
            NotifyFault::Replaced => self.manual.server = None,
            NotifyFault::EndpointLost => self.endpoint = None,
            _ => (),
        }
        Ok(())
    }

    fn replace(
        &mut self,
        expected: &Manual,
        next: &Manual,
        require: Option<Endpoint>,
    ) -> Result<(), Error> {
        // Reopen the encrypted file at every mutation boundary, before writing.
        let record = Record::read(&self.path).unwrap().unwrap();
        if require.is_some() {
            assert!(record.original == *expected && record.applied == *next);
        } else {
            assert!(record.applied == *expected && record.original == *next);
        }
        let fault = std::mem::take(&mut self.fault);
        match fault {
            Fault::AnotherWriter => self.manual.server = None,
            Fault::Stopped => self.endpoint = None,
            _ => (),
        }
        if require.is_some() && require != self.verified() {
            return Err(Error::Unverified);
        }
        if *expected != self.manual {
            return Err(Error::Conflict);
        }
        self.writes += 1;
        self.manual.server.clone_from(&next.server);
        if matches!(fault, Fault::Partial) {
            return Err(Error::Uncertain);
        }
        self.manual.enabled = next.enabled;
        match fault {
            Fault::LostReply => return Err(Error::Uncertain),
            Fault::StopAfterWrite => self.endpoint = None,
            Fault::ChangedAfterWrite => self.manual.server = None,
            Fault::ReadFailureAfterWrite => self.unreadable = true,
            _ => (),
        }
        Ok(())
    }
}

#[test]
fn cancellation_and_stale_reviews_create_no_files_or_settings() {
    let mut b = Fixture::new();
    let path = b.path.clone();
    drop(Review::new(&b).unwrap());
    assert!(Journal::pending(&path).unwrap().is_none());
    for endpoint in [
        None,
        Some(Endpoint {
            generation: 2,
            ..ENDPOINT
        }),
        Some(Endpoint {
            port: 65535,
            ..ENDPOINT
        }),
    ] {
        let review = Review::new(&b).unwrap();
        b.endpoint = endpoint;
        assert_eq!(review.confirm(&mut b, &path).err(), Some(Error::Unverified));
        b.endpoint = Some(ENDPOINT);
    }
    let review = Review::new(&b).unwrap();
    b.manual.enabled = None;
    assert_eq!(review.confirm(&mut b, &path).err(), Some(Error::Conflict));
    b.endpoint = None;
    assert_eq!(Review::new(&b).err(), Some(Error::Unverified));
    b.endpoint = Some(ENDPOINT);
    b.manual = Manual::target(ENDPOINT.port);
    assert_eq!(Review::new(&b).err(), Some(Error::Unchanged));
    for invalid in ["x\0y".into(), "x".repeat(8193)] {
        b.manual.server = Some(invalid);
        assert_eq!(Review::new(&b).err(), Some(Error::Unsupported));
    }
    assert_eq!(b.writes, 0);
    assert!(b.notifications.is_empty());
    assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 0);
}

#[test]
fn failed_notifications_roll_back_only_the_pair_we_still_own() {
    for (fault, expected) in [
        (NotifyFault::ChangeFailed, Error::Notification),
        (NotifyFault::RefreshFailed, Error::Notification),
        (NotifyFault::EndpointLost, Error::Unverified),
        (NotifyFault::Replaced, Error::Conflict),
    ] {
        let mut b = Fixture::new();
        let path = b.path.clone();
        let original = b.manual.clone();
        b.notification = fault;
        assert_eq!(
            Review::new(&b).unwrap().confirm(&mut b, &path).err(),
            Some(expected)
        );
        assert_eq!(b.notifications[0], ("changed", 1));
        if expected == Error::Conflict {
            assert!(b.manual.server.is_none());
            assert_eq!(b.writes, 1);
            assert!(Journal::pending(&path).unwrap().is_some());
        } else {
            assert!(b.manual == original);
            assert!(b.notifications.ends_with(&[("changed", 2), ("refresh", 2)]));
            assert!(Journal::pending(&path).unwrap().is_none());
        }
    }
}

#[test]
fn failed_refresh_after_restore_keeps_recovery_without_rewriting() {
    let mut b = Fixture::new();
    let path = b.path.clone();
    let original = b.manual.clone();
    let session = Review::new(&b).unwrap().confirm(&mut b, &path).unwrap();
    session.backend.notification = NotifyFault::RefreshFailed;
    assert_eq!(session.disable(), Err(Error::Notification));
    assert!(b.manual == original);
    assert_eq!(
        b.notifications,
        [
            ("changed", 1),
            ("refresh", 1),
            ("changed", 2),
            ("refresh", 2)
        ]
    );
    Journal::pending(&path)
        .unwrap()
        .unwrap()
        .restore(&mut b)
        .unwrap();
    assert_eq!(b.writes, 2);
    assert_eq!(&b.notifications[4..], &[("changed", 2), ("refresh", 2)]);
    assert!(Journal::pending(&path).unwrap().is_none());
}

// Keep the same exclusive lease through a synthetic UI session, without a
// production path, real settings adapter or network listener.
#[cfg(feature = "local-proxy")]
pub(crate) fn simulated_override(done: impl FnOnce() + 'static) -> Box<dyn FnOnce()> {
    let mut backend = Fixture::new();
    let path = backend.path.clone();
    let original = backend.manual.clone();
    let mut session = Review::new(&backend)
        .unwrap()
        .confirm(&mut backend, &path)
        .unwrap();
    let journal = session.journal.take().unwrap();
    drop(session);
    Box::new(move || {
        journal.restore(&mut backend).unwrap();
        assert!(backend.manual == original);
        assert_eq!(backend.writes, 2);
        assert!(Journal::pending(&path).unwrap().is_none());
        done();
    })
}

#[test]
fn restore_exact_values_on_disable_and_drop_even_after_endpoint_loss() {
    let mut b = Fixture::new();
    let path = b.path.clone();
    let previous = b.manual.server.clone();
    for enabled in [None, Some(false), Some(true)] {
        for server in [None, Some(String::new()), previous.clone()] {
            b.manual = Manual { enabled, server };
            b.endpoint = Some(ENDPOINT);
            let original = b.manual.clone();
            let session = Review::new(&b).unwrap().confirm(&mut b, &path).unwrap();
            assert!(session.backend.manual == Manual::target(23456));
            let revisions = [session.backend.writes as u8; 4];
            session.backend.unrelated = revisions;
            session.backend.endpoint = None;
            if enabled.is_none() {
                drop(session)
            } else {
                session.disable().unwrap()
            }
            assert!(b.manual == original);
            assert_eq!(b.unrelated, revisions);
            assert!(Journal::pending(&path).unwrap().is_none());
        }
    }
    assert_eq!(b.writes, 18);
}

#[test]
fn cannot_take_over_a_changed_setting_during_enable_or_restore() {
    for (fault, result, writes) in [
        (Fault::AnotherWriter, Error::Conflict, 0),
        (Fault::Stopped, Error::Unverified, 0),
        (Fault::StopAfterWrite, Error::Unverified, 2),
        (Fault::ChangedAfterWrite, Error::Conflict, 1),
    ] {
        let mut b = Fixture::new();
        let path = b.path.clone();
        b.fault = fault;
        assert_eq!(
            Review::new(&b).unwrap().confirm(&mut b, &path).err(),
            Some(result)
        );
        assert_eq!(b.writes, writes);
        assert_eq!(Record::read(&path).unwrap().is_some(), writes == 1);
        if result == Error::Conflict {
            assert!(b.manual.server.is_none());
        }
    }
    for fault in [Fault::None, Fault::AnotherWriter, Fault::ChangedAfterWrite] {
        let mut b = Fixture::new();
        let path = b.path.clone();
        let session = Review::new(&b).unwrap().confirm(&mut b, &path).unwrap();
        if matches!(fault, Fault::None) {
            session.backend.manual.enabled = Some(false);
        }
        session.backend.fault = fault;
        assert_eq!(session.disable(), Err(Error::Conflict));
        let external = b.manual.clone();
        let writes = b.writes;
        let recovery = Journal::pending(&path).unwrap().unwrap();
        assert_eq!(recovery.restore(&mut b), Err(Error::Conflict));
        assert!(b.manual == external);
        assert_eq!(b.writes, writes);
    }
}

#[test]
fn recovery_is_exclusive_encrypted_and_requires_an_explicit_choice() {
    let mut b = Fixture::new();
    let path = b.path.clone();
    let original = b.manual.clone();
    let mut session = Review::new(&b).unwrap().confirm(&mut b, &path).unwrap();
    assert_eq!(Journal::pending(&path).err(), Some(Error::Storage));
    assert!(profile_windows::load(&path).is_err()); // Cannot open with catalog context.
    let ciphertext = fs::read(&path).unwrap();
    let marker = b"Example.invalid";
    assert!(!ciphertext.windows(marker.len()).any(|v| v == marker));
    // Simulate losing the process: release the lease without running cleanup.
    drop(session.journal.take());
    drop(session);
    b.endpoint = Some(Endpoint {
        port: 23457,
        ..ENDPOINT
    });
    assert_eq!(
        Review::new(&b).unwrap().confirm(&mut b, &path).err(),
        Some(Error::PendingRecovery)
    );
    b.endpoint = None;
    drop(Journal::pending(&path).unwrap().unwrap());
    assert!(fs::read(&path).unwrap() == ciphertext);
    assert_eq!(b.writes, 1);
    Journal::pending(&path)
        .unwrap()
        .unwrap()
        .restore(&mut b)
        .unwrap();
    assert!(b.manual == original);
    assert!(Journal::pending(&path).unwrap().is_none());
    assert_eq!(b.writes, 2);
}

#[test]
fn interrupted_writes_never_replay_enable_or_guess_ownership() {
    let mut b = Fixture::new();
    let path = b.path.clone();
    let original = b.manual.clone();
    drop(Journal::prepare(&path, Review::new(&b).unwrap().record).unwrap());
    Journal::pending(&path)
        .unwrap()
        .unwrap()
        .restore(&mut b)
        .unwrap();
    assert_eq!(b.writes, 0);
    b.fault = Fault::LostReply;
    assert_eq!(
        Review::new(&b).unwrap().confirm(&mut b, &path).err(),
        Some(Error::Uncertain)
    );
    assert!(b.manual == Manual::target(ENDPOINT.port));
    b.fault = Fault::LostReply;
    assert_eq!(
        Journal::pending(&path).unwrap().unwrap().restore(&mut b),
        Err(Error::Uncertain)
    );
    assert!(b.manual == original);
    Journal::pending(&path)
        .unwrap()
        .unwrap()
        .restore(&mut b)
        .unwrap();
    assert_eq!(b.writes, 2);
    b.manual.enabled = None;
    b.fault = Fault::Partial;
    assert_eq!(
        Review::new(&b).unwrap().confirm(&mut b, &path).err(),
        Some(Error::Uncertain)
    );
    assert_eq!(
        Journal::pending(&path).unwrap().unwrap().restore(&mut b),
        Err(Error::Conflict)
    );
    assert_eq!(b.writes, 3);
    assert!(Record::read(&path).unwrap().is_some());
}

#[test]
fn recovery_rechecks_the_record_and_never_guesses_after_a_failed_read() {
    let mut b = Fixture::new();
    let path = b.path.clone();
    let original = b.manual.clone();
    b.fault = Fault::ReadFailureAfterWrite;
    assert_eq!(
        Review::new(&b).unwrap().confirm(&mut b, &path).err(),
        Some(Error::Uncertain)
    );
    assert_eq!(
        Journal::pending(&path).unwrap().unwrap().restore(&mut b),
        Err(Error::Uncertain)
    );
    assert_eq!(b.writes, 1);
    b.unreadable = false;
    let recovery = Journal::pending(&path).unwrap().unwrap();
    let bytes = fs::read(&path).unwrap();
    PROXY_RECOVERY.save(&path, b"null").unwrap();
    assert_eq!(recovery.restore(&mut b), Err(Error::Storage));
    assert_eq!(b.writes, 1);
    fs::write(&path, bytes).unwrap();
    b.fault = Fault::ReadFailureAfterWrite;
    assert_eq!(
        Journal::pending(&path).unwrap().unwrap().restore(&mut b),
        Err(Error::Uncertain)
    );
    assert!(b.manual == original);
    b.unreadable = false;
    Journal::pending(&path)
        .unwrap()
        .unwrap()
        .restore(&mut b)
        .unwrap();
    assert_eq!(b.writes, 2);
}

#[test]
fn unavailable_or_invalid_storage_blocks_mutation() {
    let mut b = Fixture::new();
    let path = b.path.clone();
    let lease = profile_windows::lease(&path).unwrap();
    assert_eq!(
        Review::new(&b).unwrap().confirm(&mut b, &path).err(),
        Some(Error::Storage)
    );
    drop(lease);
    for data in [
        b"bad".as_slice(),
        br#"{"original":{},"applied":{},"port":1}"#,
    ] {
        PROXY_RECOVERY.save(&path, data).unwrap();
        assert_eq!(
            Review::new(&b).unwrap().confirm(&mut b, &path).err(),
            Some(Error::Storage)
        );
    }
    assert!(PROXY_RECOVERY.save(&path, &vec![0; 65537]).is_err());
    fs::write(&path, b"unprotected").unwrap();
    assert_eq!(
        Review::new(&b).unwrap().confirm(&mut b, &path).err(),
        Some(Error::Storage)
    );
    assert_eq!(b.writes, 0);
}
