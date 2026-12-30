//! Blocking public GitHub release client. Call only from a background worker.
//! The two SHA-256 checks detect corrupt or inconsistent assets, not a compromised publisher.

use semver::Version;
use serde::Deserialize;
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{self, Read, Seek, SeekFrom, Write};
use std::path::Path;
use std::time::Duration;
use ureq::http::{StatusCode, Uri, header::LOCATION};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};

const RELEASES: &str = "https://api.github.com/repos/VincentLiu1999/Velora/releases?per_page=100";
const DOWNLOADS: &str = "https://github.com/VincentLiu1999/Velora/releases/download";
const SUMS: &str = "SHA256SUMS.txt";
const MAX_JSON: u64 = 4 * 1024 * 1024;
const MAX_SUMS: u64 = 64 * 1024;
const MAX_EXE: u64 = 256 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    Network,
    InvalidRelease,
    Integrity,
    Io,
}

#[derive(Clone, Debug)]
pub struct Release {
    pub version: String,
    pub preview: bool,
    executable: Asset,
    checksums: Asset,
}

#[derive(Clone, Debug)]
struct Asset {
    url: String,
    size: u64,
    digest: [u8; 32],
}

#[derive(Deserialize)]
struct Listing {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Attachment>,
}

#[derive(Deserialize)]
struct Attachment {
    name: String,
    state: String,
    size: u64,
    digest: Option<String>,
    browser_download_url: String,
}

fn parse_hash(text: &str) -> Option<[u8; 32]> {
    if text.len() != 64 || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut bytes = [0; 32];
    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[i * 2..i * 2 + 2], 16).ok()?;
    }
    Some(bytes)
}

impl Listing {
    fn asset(&self, name: &str, limit: u64) -> Result<Asset, Error> {
        let mut matches = self.assets.iter().filter(|asset| asset.name == name);
        let asset = matches.next().ok_or(Error::InvalidRelease)?;
        // Construct the only allowed URL locally. Never fetch an arbitrary metadata URL.
        let url = format!("{DOWNLOADS}/{}/{name}", self.tag_name);
        if matches.next().is_some()
            || asset.state != "uploaded"
            || !(1..=limit).contains(&asset.size)
            || asset.browser_download_url != url
        {
            return Err(Error::InvalidRelease);
        }
        let digest = asset
            .digest
            .as_deref()
            .and_then(|v| v.strip_prefix("sha256:"))
            .and_then(parse_hash)
            .ok_or(Error::InvalidRelease)?;
        Ok(Asset {
            url,
            size: asset.size,
            digest,
        })
    }
}

fn executable_name(version: &str) -> String {
    format!("Velora-v{version}-windows-x86_64.exe")
}

fn select(data: &[u8], current: &str, previews: bool) -> Result<Option<Release>, Error> {
    let current = Version::parse(current).map_err(|_| Error::InvalidRelease)?;
    let entries: Vec<Listing> = serde_json::from_slice(data).map_err(|_| Error::InvalidRelease)?;
    let latest = entries
        .iter()
        .filter(|item| !item.draft && (previews || !item.prerelease))
        .filter_map(|item| {
            let version = Version::parse(item.tag_name.strip_prefix('v')?).ok()?;
            (version.pre.is_empty() && version.build.is_empty() && version > current)
                .then_some((version, item))
        })
        .max_by(|a, b| a.0.cmp(&b.0));
    let Some((version, item)) = latest else {
        return Ok(None);
    };
    let version = version.to_string();
    Ok(Some(Release {
        executable: item.asset(&executable_name(&version), MAX_EXE)?,
        checksums: item.asset(SUMS, MAX_SUMS)?,
        version,
        preview: item.prerelease,
    }))
}

fn client(seconds: u64) -> ureq::Agent {
    ureq::Agent::config_builder()
        .user_agent(concat!("Velora/", env!("CARGO_PKG_VERSION")))
        .https_only(true)
        .tls_config(
            TlsConfig::builder()
                .provider(TlsProvider::NativeTls)
                .root_certs(RootCerts::PlatformVerifier)
                .build(),
        )
        .max_redirects(0)
        .max_response_header_size(32 * 1024)
        .timeout_global(Some(Duration::from_secs(seconds)))
        .timeout_connect(Some(Duration::from_secs(10)))
        .timeout_recv_response(Some(Duration::from_secs(20)))
        .timeout_per_read(Some(Duration::from_secs(20)))
        .build()
        .new_agent()
}

fn asset_redirect(location: &str) -> Result<Uri, Error> {
    let uri: Uri = location.parse().map_err(|_| Error::InvalidRelease)?;
    // Match the entire authority, not just the host, to exclude userinfo and ports.
    if uri.scheme_str() != Some("https")
        || !matches!(
            uri.authority().map(|v| v.as_str()),
            Some(
                "release-assets.githubusercontent.com"
                    | "objects.githubusercontent.com"
                    | "github-releases.githubusercontent.com"
            )
        )
    {
        return Err(Error::InvalidRelease);
    }
    Ok(uri)
}

fn fetch(asset: &Asset, seconds: u64) -> Result<ureq::BodyReader<'static>, Error> {
    // GitHub may serve the file itself or redirect once to a signed asset URL.
    let mut response = client(seconds)
        .get(&asset.url)
        .call()
        .map_err(|_| Error::Network)?;
    if matches!(response.status().as_u16(), 301 | 302 | 303 | 307 | 308) {
        let location = response
            .headers()
            .get(LOCATION)
            .and_then(|v| v.to_str().ok())
            .ok_or(Error::InvalidRelease)?;
        let uri = asset_redirect(location)?;
        response = client(seconds)
            .get(uri)
            .call()
            .map_err(|_| Error::Network)?;
    }
    if response.status() != StatusCode::OK {
        return Err(Error::InvalidRelease);
    }
    Ok(response.into_body().into_reader())
}

fn bounded(reader: impl Read, limit: u64) -> Result<Vec<u8>, Error> {
    let mut bytes = Vec::new();
    reader
        .take(limit + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| Error::Network)?;
    if bytes.len() as u64 > limit {
        return Err(Error::InvalidRelease);
    }
    Ok(bytes)
}

pub fn check(include_previews: bool) -> Result<Option<Release>, Error> {
    let response = client(20)
        .get(RELEASES)
        .header("Accept", "application/vnd.github+json")
        .call()
        .map_err(|_| Error::Network)?;
    if response.status() != StatusCode::OK {
        return Err(Error::InvalidRelease);
    }
    let bytes = bounded(response.into_body().into_reader(), MAX_JSON)?;
    select(&bytes, env!("CARGO_PKG_VERSION"), include_previews)
}

fn verify_manifest(release: &Release, bytes: &[u8]) -> Result<(), Error> {
    if bytes.len() as u64 != release.checksums.size
        || Sha256::digest(bytes)[..] != release.checksums.digest
    {
        return Err(Error::Integrity);
    }
    let name = executable_name(&release.version);
    let mut found = false;
    for line in std::str::from_utf8(bytes)
        .map_err(|_| Error::InvalidRelease)?
        .lines()
    {
        let (hash, file) = line.split_once("  ").ok_or(Error::InvalidRelease)?;
        let hash = parse_hash(hash).ok_or(Error::InvalidRelease)?;
        if file == name {
            if found || hash != release.executable.digest {
                return Err(Error::Integrity);
            }
            found = true;
        }
    }
    found.then_some(()).ok_or(Error::InvalidRelease)
}

fn verify_pe(file: &mut File) -> Result<(), Error> {
    let mut dos = [0; 64];
    file.read_exact(&mut dos).map_err(|_| Error::Integrity)?;
    let offset = u32::from_le_bytes(dos[60..64].try_into().unwrap());
    if dos[..2] != *b"MZ" || offset < 64 {
        return Err(Error::Integrity);
    }
    file.seek(SeekFrom::Start(offset.into()))
        .map_err(|_| Error::Io)?;
    let mut header = [0; 26];
    file.read_exact(&mut header).map_err(|_| Error::Integrity)?;
    let flags = u16::from_le_bytes([header[22], header[23]]);
    // Require AMD64, PE32+, IMAGE_FILE_EXECUTABLE_IMAGE and no IMAGE_FILE_DLL.
    if header[..6] != *b"PE\0\0\x64\x86" || header[24..] != [0x0b, 0x02] || flags & 0x2002 != 0x0002
    {
        return Err(Error::Integrity);
    }
    Ok(())
}

fn check_stream(
    mut input: impl Read,
    mut output: impl Write,
    asset: &Asset,
    read_error: Error,
) -> Result<(), Error> {
    let mut remaining = asset.size;
    let mut hash = Sha256::new();
    let mut buffer = [0; 64 * 1024];
    loop {
        let n = input.read(&mut buffer).map_err(|_| read_error)?;
        if n == 0 {
            break;
        }
        remaining = remaining.checked_sub(n as u64).ok_or(Error::Integrity)?;
        hash.update(&buffer[..n]);
        output.write_all(&buffer[..n]).map_err(|_| Error::Io)?;
    }
    if remaining != 0 || hash.finalize()[..] != asset.digest {
        return Err(Error::Integrity);
    }
    Ok(())
}

/// Recheck the staged file immediately before installation, without network access.
pub fn verify_file(release: &Release, path: &Path) -> Result<(), Error> {
    let mut file = File::open(path).map_err(|_| Error::Io)?;
    verify_pe(&mut file)?;
    file.rewind().map_err(|_| Error::Io)?;
    check_stream(file, io::sink(), &release.executable, Error::Io)
}

fn stage(executable: &Asset, reader: impl Read, destination: &Path) -> Result<(), Error> {
    let mut options = File::options();
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        options.share_mode(0);
    }
    let mut file = options
        .create_new(true)
        .read(true)
        .write(true)
        .open(destination)
        .map_err(|_| Error::Io)?;
    let result = (|| {
        check_stream(reader, &mut file, executable, Error::Network)?;
        file.rewind().map_err(|_| Error::Io)?;
        verify_pe(&mut file)?;
        file.sync_all().map_err(|_| Error::Io)
    })();
    drop(file);
    if result.is_err() {
        let _ = fs::remove_file(destination);
    }
    result
}

pub fn download(release: &Release, destination: &Path) -> Result<(), Error> {
    let manifest = bounded(fetch(&release.checksums, 20)?, release.checksums.size)?;
    verify_manifest(release, &manifest)?;
    stage(
        &release.executable,
        fetch(&release.executable, 300)?,
        destination,
    )
}

#[cfg(test)]
mod tests;
