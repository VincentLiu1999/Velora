//! User-confirmed portable updates. Never accept install paths from the network or CLI.

use crate::updates::{self, Error, Release};
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

pub struct Staged {
    directory: PathBuf,
    current: PathBuf,
}

impl Staged {
    fn create(current: PathBuf) -> Result<Self, Error> {
        let parent = current.parent().ok_or(Error::Io)?;
        let id = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(|_| Error::Io)?
            .as_nanos();
        // Parallel staging requests can observe the same Windows clock tick.
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
        let directory = parent.join(format!(
            ".velora-update-{}-{id}-{sequence}",
            std::process::id()
        ));
        fs::create_dir(&directory).map_err(|_| Error::Io)?;
        Ok(Self { directory, current })
    }

    fn incoming(&self) -> PathBuf {
        self.directory.join("download.part")
    }

    pub fn download(release: &Release) -> Result<Self, Error> {
        let stage = Self::create(std::env::current_exe().map_err(|_| Error::Io)?)?;
        updates::download(release, &stage.incoming())?;
        Ok(stage)
    }

    pub fn install(self, release: &Release) -> Result<(), Error> {
        // A cached download may have been changed since the user first saw it.
        updates::verify_file(release, &self.incoming())?;
        self.replace(|path| {
            // Deny writes/deletion while verifying the final file and opening its image.
            let mut options = fs::File::options();
            #[cfg(windows)]
            {
                use std::os::windows::fs::OpenOptionsExt;
                options.share_mode(1);
            }
            let _lock = options.read(true).open(path).map_err(|_| Error::Io)?;
            updates::verify_file(release, path)?;
            Command::new(path)
                .spawn()
                .map(|_| ())
                .map_err(|_| Error::Io)
        })
    }

    fn replace(&self, launch: impl FnOnce(&Path) -> Result<(), Error>) -> Result<(), Error> {
        let backup = self.directory.join("previous.exe");
        let incoming = self.incoming();
        if !regular_file(&incoming) || !regular_file(&self.current) {
            return Err(Error::Io);
        }
        // Same-volume moves only. Never overwrite another instance's new executable.
        move_new(&self.current, &backup).map_err(|_| Error::Io)?;
        if move_new(&incoming, &self.current).is_err() {
            let _ = move_new(&backup, &self.current);
            return Err(Error::Io);
        }
        if let Err(error) = launch(&self.current) {
            move_new(&self.current, &incoming).map_err(|_| Error::Io)?;
            move_new(&backup, &self.current).map_err(|_| Error::Io)?;
            return Err(error);
        }
        Ok(())
    }
}

fn regular_file(path: &Path) -> bool {
    fs::symlink_metadata(path).is_ok_and(|metadata| metadata.is_file())
}

#[cfg(windows)]
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn MoveFileW(from: *const u16, to: *const u16) -> i32;
    }
    let wide = |p: &Path| p.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let (from, to) = (wide(from), wide(to));
    // SAFETY: both buffers are NUL-terminated UTF-16 and live for the entire call.
    if unsafe { MoveFileW(from.as_ptr(), to.as_ptr()) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(())
}

#[cfg(not(windows))]
fn move_new(from: &Path, to: &Path) -> io::Result<()> {
    fs::hard_link(from, to)?;
    fs::remove_file(from)
}

impl Drop for Staged {
    fn drop(&mut self) {
        let _ = fs::remove_file(self.incoming());
        // A successful install or interrupted rollback leaves previous.exe for recovery.
        let _ = fs::remove_dir(&self.directory);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn replace_a_running_copy_and_launch_the_local_test_image() {
        // Run the move inside a disposable copy, never on the original test executable.
        let exe = std::env::current_exe().unwrap();
        if exe.file_name().unwrap() == "velora-portable-fixture.exe" {
            assert!(exe.parent().unwrap().starts_with(std::env::temp_dir()));
            let stage = Staged {
                directory: exe.parent().unwrap().to_owned(),
                current: exe,
            };
            fs::copy(&stage.current, stage.incoming()).unwrap();
            stage
                .replace(|path| {
                    let status = Command::new(path)
                        .arg("--list")
                        .stdout(std::process::Stdio::null())
                        .status()
                        .unwrap();
                    assert!(status.success());
                    Ok(())
                })
                .unwrap();
            return;
        }
        let folder = Staged::create(std::env::temp_dir().join("unused")).unwrap();
        let copy = folder.directory.join("velora-portable-fixture.exe");
        fs::copy(exe, &copy).unwrap();
        let status = Command::new(&copy)
            .args([
                "--exact",
                "install::tests::replace_a_running_copy_and_launch_the_local_test_image",
            ])
            .status()
            .unwrap();
        assert!(status.success());
        fs::remove_file(copy).unwrap();
        fs::remove_file(folder.directory.join("previous.exe")).unwrap();
    }

    #[test]
    fn restore_on_rejected_or_failed_launch_and_keep_successful_backup() {
        let stage = Staged::create(std::env::temp_dir().join("velora-test.exe")).unwrap();
        let current = stage.directory.join("fixture.exe");
        let mut stage = stage;
        stage.current = current.clone();
        let backup = stage.directory.join("previous.exe");
        fs::write(&current, b"old").unwrap();
        fs::write(stage.incoming(), b"new").unwrap();
        fs::write(&backup, b"unrelated").unwrap();
        assert_eq!(stage.replace(|_| panic!()), Err(Error::Io));
        assert_eq!(fs::read(&backup).unwrap(), b"unrelated");
        fs::remove_file(&backup).unwrap();
        for error in [Error::Integrity, Error::Io] {
            assert_eq!(stage.replace(|_| Err(error)), Err(error));
            assert_eq!(fs::read(&current).unwrap(), b"old");
        }
        stage.replace(|_| Ok(())).unwrap();
        assert_eq!(fs::read(&current).unwrap(), b"new");
        assert_eq!(fs::read(&backup).unwrap(), b"old");
        fs::remove_file(backup).unwrap();
        fs::remove_file(current).unwrap();
    }
}
