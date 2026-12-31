//! Windows boundaries for local profile input and protected per-user files.

use std::ffi::OsString;
use std::fs::{self, File, OpenOptions};
use std::io::{self, ErrorKind, Read, Write};
use std::os::windows::{
    ffi::OsStringExt,
    fs::{MetadataExt, OpenOptionsExt},
    io::AsRawHandle,
};
use std::path::{Component, Path, PathBuf, Prefix};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicU64, Ordering};
use windows_sys::Win32::{
    Foundation::LocalFree,
    Security::Cryptography::{
        CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
    },
    Storage::FileSystem::*,
    System::WindowsProgramming::{DRIVE_CDROM, DRIVE_FIXED, DRIVE_RAMDISK, DRIVE_REMOVABLE},
    UI::{Controls::Dialogs::*, Input::KeyboardAndMouse::GetActiveWindow},
};

const PROFILE_LIMIT: usize = 1024 * 1024;
// One current and one rollback set per catalog, plus links and metadata.
pub(crate) const NODE_SET_LIMIT: usize = 4 * PROFILE_LIMIT;
pub(crate) const MAX_CATALOGS: usize = 8;
const CATALOG_LIMIT: usize = MAX_CATALOGS * (2 * NODE_SET_LIMIT + 64 * 1024);
const CATALOG: ProtectedFile = ProtectedFile {
    context: b"Velora local catalog v1",
    limit: CATALOG_LIMIT,
    prefix: "catalog",
};

#[cfg(test)]
pub(crate) const PROXY_RECOVERY: ProtectedFile = ProtectedFile {
    context: b"Velora manual proxy recovery v1",
    limit: 64 * 1024,
    prefix: "proxy-recovery",
};

// Best effort for temporary plaintext buffers, not a guarantee about copies
// inside parsers, allocators, the OS or the Go runtime.
pub(crate) struct PrivateBytes(pub(crate) Vec<u8>);

impl Drop for PrivateBytes {
    fn drop(&mut self) {
        for byte in &mut self.0 {
            // SAFETY: the vector is exclusively borrowed until the write completes.
            unsafe { std::ptr::write_volatile(byte, 0) };
        }
    }
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum ReadError {
    Invalid,
    TooLarge,
}

/// Call on the window thread so that the native dialog has the correct owner.
pub(crate) fn pick() -> Result<Option<PathBuf>, ()> {
    let mut path = vec![0u16; 32_768];
    let mut dialog = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as u32,
        // SAFETY: this queries only the calling thread's active window.
        hwndOwner: unsafe { GetActiveWindow() },
        lpstrFilter: windows_sys::w!("YAML (*.yaml;*.yml)\0*.yaml;*.yml\0"),
        nFilterIndex: 1,
        lpstrFile: path.as_mut_ptr(),
        nMaxFile: path.len() as u32,
        Flags: OFN_EXPLORER
            | OFN_FILEMUSTEXIST
            | OFN_PATHMUSTEXIST
            | OFN_HIDEREADONLY
            | OFN_NOCHANGEDIR
            | OFN_DONTADDTORECENT
            | OFN_NODEREFERENCELINKS
            | OFN_NONETWORKBUTTON,
        ..Default::default()
    };
    // SAFETY: the double-NUL filter and writable UTF-16 buffer outlive the modal call.
    unsafe {
        if GetOpenFileNameW(&mut dialog) == 0 {
            return if CommDlgExtendedError() == 0 {
                Ok(None)
            } else {
                Err(())
            };
        }
    }
    let len = path.iter().position(|&c| c == 0).ok_or(())?;
    Ok(Some(PathBuf::from(OsString::from_wide(&path[..len]))))
}

fn valid_component(part: Component<'_>) -> bool {
    let Component::Normal(name) = part else {
        return false;
    };
    let name = name.to_string_lossy();
    if name.contains([':', '\0']) || name.ends_with(['.', ' ']) {
        return false;
    }
    // DOS devices are recognized even with a directory prefix or extension.
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    !matches!(
        stem.as_str(),
        "CON" | "NUL" | "PRN" | "AUX" | "CONIN$" | "CONOUT$"
    ) && !["COM", "LPT"].iter().any(|prefix| {
        stem.strip_prefix(prefix)
            .is_some_and(|suffix| suffix.chars().count() == 1 && "0123456789¹²³".contains(suffix))
    })
}

const NO_LINKS: u32 = FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL;

fn check_local(file: &File, directory: bool) -> io::Result<fs::Metadata> {
    let metadata = file.metadata()?;
    let excluded = FILE_ATTRIBUTE_REPARSE_POINT
        | FILE_ATTRIBUTE_OFFLINE
        | FILE_ATTRIBUTE_RECALL_ON_OPEN
        | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS;
    // SAFETY: file owns the handle for the duration of the call.
    if unsafe { GetFileType(file.as_raw_handle()) } != FILE_TYPE_DISK
        || metadata.file_attributes() & excluded != 0
        || metadata.is_dir() != directory
        || (!directory && !metadata.is_file())
    {
        return Err(ErrorKind::InvalidInput.into());
    }
    Ok(metadata)
}

/// Hold parent directories without delete sharing until the leaf is opened/replaced.
fn local_parents(path: &Path, create: bool) -> io::Result<Vec<File>> {
    let mut parts = path.components();
    let Some(Component::Prefix(prefix)) = parts.next() else {
        return Err(ErrorKind::InvalidInput.into());
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        return Err(ErrorKind::InvalidInput.into());
    };
    if parts.next() != Some(Component::RootDir)
        || !parts.clone().all(valid_component)
        || parts.next_back().is_none()
    {
        return Err(ErrorKind::InvalidInput.into());
    }
    let root = [letter as u16, b':' as u16, b'\\' as u16, 0];
    // SAFETY: root is a NUL-terminated drive root.
    if !matches!(
        unsafe { GetDriveTypeW(root.as_ptr()) },
        DRIVE_FIXED | DRIVE_REMOVABLE | DRIVE_CDROM | DRIVE_RAMDISK
    ) {
        return Err(ErrorKind::InvalidInput.into());
    }
    let mut parents = Vec::new();
    let mut dir = PathBuf::from(prefix.as_os_str());
    dir.push(r"\");
    let mut options = OpenOptions::new();
    options
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(FILE_SHARE_READ | FILE_SHARE_WRITE)
        .custom_flags(NO_LINKS | FILE_FLAG_BACKUP_SEMANTICS);
    for part in parts {
        dir.push(part);
        let handle = match options.open(&dir) {
            Err(e) if create && e.kind() == ErrorKind::NotFound => {
                if let Err(error) = fs::create_dir(&dir)
                    && error.kind() != ErrorKind::AlreadyExists
                {
                    return Err(error);
                }
                options.open(&dir)?
            }
            result => result?,
        };
        check_local(&handle, true)?;
        parents.push(handle);
    }
    Ok(parents)
}

fn read_bounded(path: &Path, limit: usize) -> io::Result<Vec<u8>> {
    let _parents = local_parents(path, false)?;
    let file = OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(NO_LINKS)
        .open(path)?;
    let size = check_local(&file, false)?.len();
    if size > limit as u64 {
        return Err(ErrorKind::FileTooLarge.into());
    }
    let mut bytes = Vec::with_capacity(size as usize);
    file.take(limit as u64 + 1).read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(ErrorKind::FileTooLarge.into());
    }
    Ok(bytes)
}

pub(crate) fn read_local(path: &Path) -> Result<Vec<u8>, ReadError> {
    let bytes = read_bounded(path, PROFILE_LIMIT).map_err(|e| match e.kind() {
        ErrorKind::FileTooLarge => ReadError::TooLarge,
        _ => ReadError::Invalid,
    })?;
    if bytes.is_empty() || bytes.contains(&0) {
        return Err(ReadError::Invalid);
    }
    Ok(bytes)
}

pub(crate) struct ProtectedFile {
    context: &'static [u8],
    limit: usize,
    prefix: &'static str,
}

impl ProtectedFile {
    fn protected_limit(&self) -> usize {
        self.limit + 64 * 1024
    }

    fn dpapi(&self, bytes: &[u8], protect: bool) -> Result<Vec<u8>, ()> {
        let (input_limit, output_limit) = if protect {
            (self.limit, self.protected_limit())
        } else {
            (self.protected_limit(), self.limit)
        };
        if bytes.is_empty() || bytes.len() > input_limit {
            return Err(());
        }
        let blob = |data: &[u8]| CRYPT_INTEGER_BLOB {
            cbData: data.len() as u32,
            pbData: data.as_ptr().cast_mut(),
        };
        let input = blob(bytes);
        // Public context, not a key. Keep unrelated DPAPI blobs out of this format.
        let context = blob(self.context);
        let mut output = CRYPT_INTEGER_BLOB::default();
        // SAFETY: DPAPI reads the input slices synchronously. On success it returns
        // a LocalAlloc buffer of cbData bytes; copy before wiping and freeing it.
        unsafe {
            let ok = if protect {
                CryptProtectData(
                    &input,
                    null(),
                    &context,
                    null(),
                    null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                )
            } else {
                CryptUnprotectData(
                    &input,
                    null_mut(),
                    &context,
                    null(),
                    null(),
                    CRYPTPROTECT_UI_FORBIDDEN,
                    &mut output,
                )
            };
            if ok == 0 || output.pbData.is_null() {
                return Err(());
            }
            let data = std::slice::from_raw_parts_mut(output.pbData, output.cbData as usize);
            let result = (1..=output_limit)
                .contains(&data.len())
                .then(|| data.to_vec())
                .ok_or(());
            if !protect {
                for byte in data {
                    std::ptr::write_volatile(byte, 0);
                }
            }
            LocalFree(output.pbData.cast());
            result
        }
    }

    pub(crate) fn load(&self, path: &Path) -> Result<Option<Vec<u8>>, ()> {
        match read_bounded(path, self.protected_limit()) {
            Ok(bytes) => self.dpapi(&bytes, false).map(Some),
            Err(e) if e.kind() == ErrorKind::NotFound => Ok(None),
            Err(_) => Err(()),
        }
    }

    pub(crate) fn save(&self, path: &Path, bytes: &[u8]) -> Result<(), ()> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let encrypted = self.dpapi(bytes, true)?;
        let _parents = local_parents(path, true).map_err(|_| ())?;
        for _ in 0..16 {
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let temp =
                path.with_file_name(format!(".{}-{}-{id}.tmp", self.prefix, std::process::id()));
            let mut file = match File::create_new(&temp) {
                Ok(file) => file,
                Err(e) if e.kind() == ErrorKind::AlreadyExists => continue,
                Err(_) => return Err(()),
            };
            let written = file.write_all(&encrypted).and_then(|()| file.sync_all());
            drop(file);
            if written.and_then(|()| fs::rename(&temp, path)).is_err() {
                let _ = fs::remove_file(&temp);
                return Err(());
            }
            return Ok(());
        }
        Err(())
    }
}

// Keep one writer per file. The empty sidecar holds no data; an OS handle,
// not its existence, owns the lease.
pub(crate) fn lease(path: &Path) -> io::Result<File> {
    open_lease(path, true)
}

pub(crate) fn open_lease(path: &Path, create: bool) -> io::Result<File> {
    let _parents = local_parents(path, create)?;
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(create)
        .truncate(false)
        .share_mode(0)
        .custom_flags(NO_LINKS)
        .open(path.with_extension("lock"))?;
    check_local(&file, false)?;
    Ok(file)
}

pub(crate) fn load(path: &Path) -> Result<Option<Vec<u8>>, ()> {
    CATALOG.load(path)
}

pub(crate) fn save(path: &Path, bytes: &[u8]) -> Result<(), ()> {
    CATALOG.save(path, bytes)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    pub(crate) struct Scratch(pub(crate) PathBuf);

    impl Scratch {
        pub(crate) fn new() -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(0);
            let id = NEXT.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir()
                .join(format!("velora-profile-test-{}-{id}", std::process::id()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn rejects_nonlocal_paths_devices_and_streams_before_opening() {
        for name in [
            r"relative.yaml",
            r"C:relative.yaml",
            r"\\invalid\share\x.yaml",
            r"\\?\C:\x.yaml",
            r"\\.\NUL",
            r"C:\x:stream",
            r"C:\..\x.yaml",
            r"C:\con.yaml",
            r"C:\lpt2.yaml",
            "C:\\x\0.yaml",
        ] {
            assert_eq!(
                local_parents(Path::new(name), false).unwrap_err().kind(),
                ErrorKind::InvalidInput
            );
        }
    }

    #[test]
    fn local_input_is_bounded_and_rejects_binary_data() {
        let scratch = Scratch::new();
        assert_eq!(read_local(&scratch.0), Err(ReadError::Invalid));
        let path = scratch.0.join("sample.yaml");
        fs::write(&path, b"abc\0xyz").unwrap();
        assert_eq!(read_local(&path), Err(ReadError::Invalid));
        fs::write(&path, vec![b'a'; PROFILE_LIMIT]).unwrap();
        assert_eq!(read_local(&path).unwrap().len(), PROFILE_LIMIT);
        OpenOptions::new()
            .append(true)
            .open(&path)
            .unwrap()
            .write_all(b"x")
            .unwrap();
        assert_eq!(read_local(&path), Err(ReadError::TooLarge));
    }

    #[test]
    fn catalog_is_encrypted_and_failed_replacement_preserves_previous_bytes() {
        let scratch = Scratch::new();
        let path = scratch.0.join("data/catalog");
        assert_eq!(load(&path), Ok(None));
        let sample = br#"{"name":"Synthetic test entry"}"#;
        save(&path, sample).unwrap();
        let encrypted = fs::read(&path).unwrap();
        assert!(!encrypted.windows(sample.len()).any(|chunk| chunk == sample));
        assert_eq!(load(&path).unwrap().unwrap(), sample);
        // Force a rename failure independent of the volume's file-sharing semantics.
        assert!(save(path.parent().unwrap(), b"{}").is_err());
        assert_eq!(fs::read_dir(&scratch.0).unwrap().count(), 1);
        assert!(save(&path, &vec![0; CATALOG_LIMIT + 1]).is_err());
        assert_eq!(fs::read(&path).unwrap(), encrypted);
        assert_eq!(fs::read_dir(path.parent().unwrap()).unwrap().count(), 1);
        save(&path, b"{}").unwrap();
        assert_eq!(load(&path).unwrap().unwrap(), b"{}");
        fs::write(&path, b"unprotected").unwrap();
        assert!(load(&path).is_err());
        File::create(&path)
            .unwrap()
            .set_len(CATALOG.protected_limit() as u64 + 1)
            .unwrap();
        assert!(load(&path).is_err());
    }
}
