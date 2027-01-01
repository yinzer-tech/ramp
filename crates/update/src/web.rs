//! Talking to GitHub.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use serde::Deserialize;
use sha2::{Digest, Sha256};
use ureq::Agent;
use ureq::tls::TlsConfig;
use ureq::unversioned::transport::DefaultConnector;

use crate::names::Names;
use crate::{Release, order};

const GITHUB: &str = "https://api.github.com/repos/yinzer-tech/ramp/releases?per_page=20";
const FILE: &str = "ramp.zip";
/// A list of releases is far smaller, and a card's download too.
const MOST_TEXT: u64 = 4 << 20;
const MOST: u64 = 1 << 30;

#[derive(Deserialize)]
struct Found {
    tag_name: String,
    draft: bool,
    body: Option<String>,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    browser_download_url: String,
    digest: Option<String>,
}

pub struct Web {
    agent: Agent,
    releases: String,
}

impl Default for Web {
    fn default() -> Self {
        // The tests have a server of their own.
        Self::new(&std::env::var("YINZ_RELEASES").unwrap_or_else(|_| GITHUB.into()))
    }
}

impl Web {
    pub fn new(releases: &str) -> Self {
        let tls = TlsConfig::builder().unversioned_rustls_crypto_provider(Arc::new(rustls_rustcrypto::provider()));
        let config = Agent::config_builder()
            .tls_config(tls.build())
            .user_agent("yinz")
            .timeout_connect(Some(Duration::from_secs(15)))
            .timeout_recv_response(Some(Duration::from_secs(20)))
            // Wi-Fi can go quiet without the connection ending.
            .timeout_per_read(Some(Duration::from_secs(20)))
            .build();
        Self { agent: Agent::with_parts(config, DefaultConnector::new(), Names), releases: releases.into() }
    }

    /// The newest release that is newer than `installed`. One that doesn't say
    /// which it is counts as older than all.
    pub fn newer(&self, installed: &str) -> io::Result<Option<Release>> {
        let mut answer = self.agent.get(&self.releases).call().map_err(io::Error::other)?;
        let text = answer.body_mut().with_config().limit(MOST_TEXT).read_to_string().map_err(io::Error::other)?;
        newest(&text, installed)
    }
}

pub(crate) fn newest(list: &str, installed: &str) -> io::Result<Option<Release>> {
    let found: Vec<Found> = serde_json::from_str(list)?;
    let releases = found.into_iter().filter(|f| !f.draft).filter_map(|f| {
        let order = order(&f.tag_name)?;
        let asset = f.assets.into_iter().find(|a| a.name == FILE && a.size <= MOST)?;
        let sha256 = asset.digest?.strip_prefix("sha256:")?.to_ascii_lowercase();
        let (notes, size, url) = (f.body.unwrap_or_default(), asset.size, asset.browser_download_url);
        Some((order, Release { version: f.tag_name, notes, size, url, sha256 }))
    });
    let newest = releases.max_by_key(|(order, _)| *order);
    Ok(newest.filter(|(new, _)| order(installed).is_none_or(|old| *new > old)).map(|(_, release)| release))
}

/// Get a release onto the card, carrying on from what is there already. `at` is
/// told how many bytes have arrived, and says whether to go on. Returns the file,
/// or None if it was told to stop.
pub fn fetch(
    web: &Web,
    card: &Path,
    release: &Release,
    mut at: impl FnMut(u64) -> bool,
) -> io::Result<Option<PathBuf>> {
    let folder = card.join("Saves/Yinz/update");
    let path = folder.join(format!("{}.zip", release.version));
    // Parts of other versions are no use any more.
    for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
        if entry.path() != path {
            let _ = fs::remove_file(entry.path());
        }
    }
    fs::create_dir_all(&folder)?;
    let mut failures = 0;
    loop {
        let before = fs::metadata(&path).map_or(0, |m| m.len());
        if before > release.size {
            fs::remove_file(&path)?;
            continue;
        }
        if before == release.size {
            break;
        }
        match carry_on(web, &path, before, release, &mut at) {
            Ok(true) => {}
            Ok(false) => return Ok(None),
            Err(e) => {
                eprintln!("The download stopped: {e}");
                // Any progress at all is a reason to keep trying.
                let more = fs::metadata(&path).is_ok_and(|m| m.len() > before);
                failures = if more { 1 } else { failures + 1 };
                // A full card won't get better.
                if failures >= 5 || e.kind() == io::ErrorKind::StorageFull {
                    return Err(e);
                }
                // In small steps, so that stopping doesn't have to wait.
                for _ in 0..failures * 10 {
                    if !at(before) {
                        return Ok(None);
                    }
                    std::thread::sleep(Duration::from_millis(200));
                }
            }
        }
    }
    if sum(&path)? != release.sha256 {
        fs::remove_file(&path)?;
        return Err(io::Error::new(io::ErrorKind::InvalidData, "the download is damaged"));
    }
    Ok(Some(path))
}

/// Add to the file until it is complete (true) or told to stop (false).
fn carry_on(
    web: &Web,
    path: &Path,
    from: u64,
    release: &Release,
    at: &mut impl FnMut(u64) -> bool,
) -> io::Result<bool> {
    let request = web.agent.get(&release.url).header("Range", format!("bytes={from}-"));
    let answer = request.call().map_err(io::Error::other)?;
    // 206 carries on. 200 is a server that only sends all of it.
    let mut size = from;
    let mut file = if answer.status() == 206 {
        let range = answer.headers().get("Content-Range").and_then(|r| r.to_str().ok()).unwrap_or_default();
        if !range.starts_with(&format!("bytes {from}-")) {
            return Err(io::Error::other("the server sent another part"));
        }
        OpenOptions::new().create(true).append(true).open(path)?
    } else {
        size = 0;
        File::create(path)?
    };
    let mut body = answer.into_body().into_reader();
    let mut buffer = vec![0u8; 64 * 1024];
    while size < release.size {
        if !at(size) {
            return Ok(false);
        }
        let n = body.read(&mut buffer)?;
        if n == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        file.write_all(&buffer[..n])?;
        size += n as u64;
    }
    file.sync_all()?;
    Ok(true)
}

fn sum(path: &Path) -> io::Result<String> {
    let mut file = File::open(path)?;
    let mut sum = Sha256::new();
    let mut buffer = vec![0u8; 64 * 1024];
    loop {
        match file.read(&mut buffer)? {
            0 => break,
            n => sum.update(&buffer[..n]),
        }
    }
    Ok(sum.finalize().iter().map(|b| format!("{b:02x}")).collect())
}
