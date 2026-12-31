//! Manual proxy transaction protocol. No Windows settings adapter yet: the
//! partial development listener cannot supply a verified endpoint.
use crate::profile_windows::{self, PROXY_RECOVERY, PrivateBytes};
use serde::{Deserialize, Serialize};
use std::{
    fs::File,
    path::{Path, PathBuf},
};

mod tests;
#[cfg(feature = "local-proxy")]
pub(crate) use tests::simulated_override;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Error {
    Unverified,
    Unsupported,
    Unchanged,
    Conflict,
    Storage,
    PendingRecovery,
    Uncertain,
    Notification,
}

// A fresh generation is required even when a new listener reuses a port.
#[derive(Clone, Copy, PartialEq, Eq)]
struct Endpoint {
    generation: u64,
    port: u16,
}

// An absent value is not equivalent to a disabled switch or an empty string.
// Do not capture bypass rules, auto-configuration or machine-wide settings.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Manual {
    enabled: Option<bool>,
    server: Option<String>,
}

impl Manual {
    fn target(port: u16) -> Self {
        Self {
            enabled: Some(true),
            server: Some(format!("http=127.0.0.1:{port};https=127.0.0.1:{port}")),
        }
    }
}

trait Backend {
    // Listening, a saved preference or a successful bind is not verification.
    fn verified(&self) -> Option<Endpoint>;
    fn read(&self) -> Result<Manual, Error>;

    // Model separate settings-change and refresh acknowledgements. Neither
    // operation is evidence that the owned pair remained unchanged.
    fn settings_changed(&mut self) -> Result<(), Error>;
    fn refresh(&mut self) -> Result<(), Error>;

    // Compare both owned values and, on enable, the current verified session
    // at the mutation boundary. Conflict/Unverified mean NO write occurred.
    // Any possible partial write or lost acknowledgement must be Uncertain.
    fn replace(
        &mut self,
        expected: &Manual,
        next: &Manual,
        require: Option<Endpoint>,
    ) -> Result<(), Error>;
}

fn notify(backend: &mut impl Backend, expected: &Manual) -> Result<(), Error> {
    backend.settings_changed()?;
    backend.refresh()?;
    if backend.read()? != *expected {
        return Err(Error::Conflict);
    }
    Ok(())
}

#[derive(PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Record {
    original: Manual,
    applied: Manual,
    port: u16,
}

impl Record {
    fn valid(&self) -> bool {
        self.port >= 1024
            && self.applied == Manual::target(self.port)
            && self.original != self.applied
            && self
                .original
                .server
                .as_ref()
                .is_none_or(|value| !value.contains('\0') && value.encode_utf16().count() <= 8192)
    }

    fn read(path: &Path) -> Result<Option<Self>, Error> {
        let Some(bytes) = PROXY_RECOVERY.load(path).map_err(|_| Error::Storage)? else {
            return Ok(None);
        };
        let bytes = PrivateBytes(bytes);
        let record: Option<Self> = serde_json::from_slice(&bytes.0).map_err(|_| Error::Storage)?;
        // Require the exact schema, including explicit nulls for absent values.
        if record.as_ref().is_some_and(|v| !v.valid())
            || PrivateBytes(serde_json::to_vec(&record).map_err(|_| Error::Storage)?).0 != bytes.0
        {
            return Err(Error::Storage);
        }
        Ok(record)
    }
}

// The original server may contain private data. Never derive Debug or return
// it to the UI. Only the proposed loopback port and impact flags are public.
struct Review {
    endpoint: Endpoint,
    record: Record,
}

impl Review {
    fn new(backend: &impl Backend) -> Result<Self, Error> {
        let endpoint = backend.verified().ok_or(Error::Unverified)?;
        let record = Record {
            original: backend.read()?,
            applied: Manual::target(endpoint.port),
            port: endpoint.port,
        };
        if record.original == record.applied {
            return Err(Error::Unchanged);
        }
        if !record.valid() {
            return Err(Error::Unsupported);
        }
        Ok(Self { endpoint, record })
    }

    // Dropping the review cancels it without creating even a lock file.
    fn confirm<'a, B: Backend>(
        self,
        backend: &'a mut B,
        path: &Path,
    ) -> Result<Session<'a, B>, Error> {
        if backend.verified() != Some(self.endpoint) {
            return Err(Error::Unverified);
        }
        if backend.read()? != self.record.original {
            return Err(Error::Conflict);
        }
        let journal = Journal::prepare(path, self.record)?;
        let record = &journal.record;
        match backend.replace(&record.original, &record.applied, Some(self.endpoint)) {
            Err(e @ (Error::Conflict | Error::Unverified)) => {
                journal.clear()?;
                return Err(e);
            }
            Err(_) => return Err(Error::Uncertain),
            Ok(()) => (),
        }
        if backend.read()? != record.applied {
            return Err(Error::Conflict);
        }
        if backend.verified() != Some(self.endpoint) {
            journal.restore(backend)?;
            return Err(Error::Unverified);
        }
        if let Err(error) = notify(backend, &record.applied) {
            // A missing acknowledgement is not permission to leave a new
            // override in place. Roll back only if we still own both values.
            if error == Error::Notification {
                journal.restore(backend)?;
            }
            return Err(error);
        }
        let session = Session {
            backend,
            journal: Some(journal),
        };
        if session.backend.verified() != Some(self.endpoint) {
            session.disable()?;
            return Err(Error::Unverified);
        }
        Ok(session)
    }
}

struct Journal {
    path: PathBuf,
    _lease: File,
    record: Record,
}

impl Journal {
    fn prepare(path: &Path, record: Record) -> Result<Self, Error> {
        let lease = profile_windows::lease(path).map_err(|_| Error::Storage)?;
        if Record::read(path)?.is_some() {
            return Err(Error::PendingRecovery);
        }
        let bytes = PrivateBytes(serde_json::to_vec(&record).map_err(|_| Error::Storage)?);
        PROXY_RECOVERY
            .save(path, &bytes.0)
            .map_err(|_| Error::Storage)?;
        let journal = Self {
            path: path.to_owned(),
            _lease: lease,
            record,
        };
        journal.check()?;
        Ok(journal)
    }

    // A previous process might have stopped before OR after the actual write.
    // Inspecting the record does not grant permission to change settings.
    fn pending(path: &Path) -> Result<Option<Self>, Error> {
        let Some(record) = Record::read(path)? else {
            return Ok(None);
        };
        let lease = profile_windows::open_lease(path, false).map_err(|_| Error::Storage)?;
        let journal = Self {
            path: path.to_owned(),
            _lease: lease,
            record,
        };
        journal.check()?;
        Ok(Some(journal))
    }

    fn check(&self) -> Result<(), Error> {
        if Record::read(&self.path)?.as_ref() != Some(&self.record) {
            return Err(Error::Storage);
        }
        Ok(())
    }

    fn clear(self) -> Result<(), Error> {
        self.check()?;
        // Atomically replace private data with a protected empty marker.
        PROXY_RECOVERY
            .save(&self.path, b"null")
            .map_err(|_| Error::Storage)
    }

    fn restore(self, backend: &mut impl Backend) -> Result<(), Error> {
        self.check()?;
        let current = backend.read()?;
        if current != self.record.original {
            if current != self.record.applied {
                return Err(Error::Conflict);
            }
            backend.replace(&current, &self.record.original, None)?;
            if backend.read()? != self.record.original {
                return Err(Error::Conflict);
            }
        }
        // Recovery can resume after restoring the values but before a refresh
        // was acknowledged. Never rewrite an already-restored pair.
        notify(backend, &self.record.original)?;
        self.clear()
    }
}

struct Session<'a, B: Backend> {
    backend: &'a mut B,
    journal: Option<Journal>,
}

impl<B: Backend> Session<'_, B> {
    // Disable Velora's override, not an existing proxy the user had enabled.
    fn disable(mut self) -> Result<(), Error> {
        self.journal.take().unwrap().restore(self.backend)
    }
}

impl<B: Backend> Drop for Session<'_, B> {
    fn drop(&mut self) {
        // Explicit shutdown reports errors. As a last resort try once, keeping
        // the recovery record on failure. Never retry a failed explicit call.
        if let Some(journal) = self.journal.take() {
            let _ = journal.restore(self.backend);
        }
    }
}
