use crate::{
    library::{self, NAMES, component, entries},
    storage,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, AtomicU64, Ordering::Relaxed},
    time::Duration,
};
const MAX: u64 = 160 << 20;
pub const LABELS: [&str; 3] = ["Super Resolution", "Ray Reconstruction", "Frame Generation"];

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Item {
    pub kind: usize,
    pub version: String,
    pub sha: String,
    pub source: String,
}
impl Item {
    pub fn path(&self, data: &Path) -> PathBuf {
        data.join("catalog").join(&self.sha).join(NAMES[self.kind])
    }
}
/// State of the running download. The window reads it while a worker thread downloads.
#[derive(Default)]
pub struct Progress {
    active: AtomicBool,
    cancelled: AtomicBool,
    done: AtomicU64,
    total: AtomicU64,
}
pub static DOWNLOAD: Progress = Progress {
    active: AtomicBool::new(false),
    cancelled: AtomicBool::new(false),
    done: AtomicU64::new(0),
    total: AtomicU64::new(0),
};
impl Progress {
    /// Received bytes and, if the server names it, the full size. `None` without a download.
    pub fn get(&self) -> Option<(u64, Option<u64>)> {
        let total = self.total.load(Relaxed);
        self.active
            .load(Relaxed)
            .then(|| (self.done.load(Relaxed), (total > 0).then_some(total)))
    }
    /// Stops the download at the next received block, at the latest after the stall timeout.
    pub fn cancel(&self) {
        self.cancelled.store(true, Relaxed)
    }
    fn start(&self) -> Running<'_> {
        self.cancelled.store(false, Relaxed);
        self.done.store(0, Relaxed);
        self.total.store(0, Relaxed);
        self.active.store(true, Relaxed);
        Running(self)
    }
}
struct Running<'a>(&'a Progress);
impl Drop for Running<'_> {
    fn drop(&mut self) {
        self.0.active.store(false, Relaxed)
    }
}

pub fn hash(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
pub fn limited(input: impl Read) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    input.take(MAX + 1).read_to_end(&mut bytes)?;
    ensure!(bytes.len() as u64 <= MAX, "DLL über 160 MiB");
    Ok(bytes)
}
pub fn inspect(kind: usize, data: &[u8]) -> Result<String> {
    ensure!(kind < 3, "Unbekannte Komponente");
    let pe =
        pelite::PeFile::from_bytes(data).map_err(|_| anyhow::anyhow!("Ungültiges PE-Abbild"))?;
    ensure!(
        pe.file_header().Machine == 0x8664 && pe.file_header().Characteristics & 0x2000 != 0,
        "Nur x86-64-DLLs"
    );
    let name = pe
        .exports()
        .and_then(|e| e.dll_name())
        .ok()
        .context("DLL-Exportname fehlt")?;
    ensure!(
        name.to_str()?
            .as_bytes()
            .eq_ignore_ascii_case(NAMES[kind].as_bytes()),
        "Dateiname und interner DLL-Typ widersprechen sich"
    );
    let v = pe
        .resources()
        .ok()
        .and_then(|r| r.version_info().ok())
        .and_then(|i| i.fixed())
        .context("Produktversion fehlt")?
        .dwProductVersion;
    Ok(format!("{}.{}.{}.{}", v.Major, v.Minor, v.Patch, v.Build))
}
pub fn read(p: &Path) -> Result<(Vec<u8>, Item)> {
    let kind = component(p).context("Falscher DLL-Dateiname")?;
    ensure!(p.is_file() && !p.is_symlink(), "Keine reguläre Datei");
    let b = limited(library::open_regular(p)?)?;
    let item = Item {
        kind,
        version: inspect(kind, &b)?,
        sha: hash(&b),
        source: "Lokal".into(),
    };
    Ok((b, item))
}
pub fn put(root: &Path, kind: usize, data: &[u8], source: &str) -> Result<Item> {
    let item = Item {
        kind,
        version: inspect(kind, data)?,
        sha: hash(data),
        source: source.into(),
    };
    let p = item.path(root);
    let dir = p.parent().unwrap();
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(data)?;
    tmp.as_file().sync_all()?;
    tmp.persist(&p)?;
    storage::save(&dir.join("item.json"), &item)?;
    Ok(item)
}
/// Sort key for "310.10.0.0" or "v310.10". Trailing zeros do not count.
pub fn version_key(version: &str) -> Vec<u64> {
    let mut key: Vec<u64> = version
        .trim_start_matches('v')
        .split('.')
        .map(|s| s.parse().unwrap_or(0))
        .collect();
    while key.last() == Some(&0) {
        key.pop();
    }
    key
}
pub fn items(root: &Path) -> Vec<Item> {
    let mut all: Vec<Item> = entries(&root.join("catalog"))
        .filter_map(|d| {
            let item: Item = storage::load(&d.join("item.json")).ok()?;
            (item.kind < 3
                && item.sha.len() == 64
                && item.sha.bytes().all(|c| c.is_ascii_hexdigit())
                && item.path(root).parent() == Some(&d)
                && item.path(root).is_file())
            .then_some(item)
        })
        .collect();
    all.sort_by_cached_key(|i| (std::cmp::Reverse(version_key(&i.version)), i.kind));
    all
}
pub fn import(root: &Path, file: &Path) -> Result<String> {
    if file
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("zip"))
    {
        let mut archive = zip::ZipArchive::new(fs::File::open(file)?)?;
        ensure!(archive.len() <= 10_000, "Zu viele Archiveinträge");
        let mut found = Vec::new();
        for n in 0..archive.len() {
            let f = archive.by_index(n)?;
            let Some(p) = f.enclosed_name() else { continue };
            if let Some(k) = component(&p) {
                ensure!(
                    !found.iter().any(|(i, _)| *i == k),
                    "Mehrere Varianten im Archiv. Eine DLL einzeln auswählen."
                );
                let b = limited(f)?;
                inspect(k, &b)?;
                found.push((k, b))
            }
        }
        ensure!(!found.is_empty(), "Keine DLSS-DLL enthalten");
        for (k, b) in &found {
            put(root, *k, b, "Lokales ZIP")?;
        }
        Ok(format!("{} Komponenten importiert", found.len()))
    } else {
        let (data, item) = read(file)?;
        put(root, item.kind, &data, "Lokale Datei")?;
        Ok(format!("{} {} importiert", LABELS[item.kind], item.version))
    }
}
/// Limits for connecting and for silence. A slow but steady download may take as long as it needs.
struct Limits {
    connect: Duration,
    stall: Duration,
}
const LIMITS: Limits = Limits {
    connect: Duration::from_secs(20),
    stall: Duration::from_secs(30),
};
fn fetch(
    url: &str,
    max: u64,
    https: bool,
    limits: &Limits,
    progress: &Progress,
) -> Result<Vec<u8>> {
    let _running = progress.start();
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(https)
        .timeout_resolve(Some(limits.connect))
        .timeout_connect(Some(limits.connect))
        .timeout_recv_response(Some(limits.stall))
        .timeout_per_read(Some(limits.stall))
        .timeout_per_write(Some(limits.stall))
        .build()
        .into();
    let mut response = agent
        .get(url)
        .header("User-Agent", "Linux-DLSS-Manager")
        // Compressed transfers would make the progress differ from the announced size.
        .header("Accept-Encoding", "identity")
        .call()
        .context("Verbindung fehlgeschlagen. Internetverbindung prüfen und erneut versuchen")?;
    let total = response.body().content_length().unwrap_or(0);
    ensure!(total <= max, "Datei ist größer als erlaubt");
    progress.total.store(total, Relaxed);
    let mut data = Vec::new();
    let mut block = vec![0; 64 << 10];
    let mut reader = response.body_mut().as_reader();
    loop {
        ensure!(!progress.cancelled.load(Relaxed), "Download abgebrochen");
        let n = reader.read(&mut block).context(
            "Download unterbrochen. Es kommen keine Daten mehr an, bitte erneut versuchen",
        )?;
        if n == 0 {
            break;
        }
        ensure!(
            (data.len() + n) as u64 <= max,
            "Datei ist größer als erlaubt"
        );
        data.extend_from_slice(&block[..n]);
        progress.done.store(data.len() as u64, Relaxed);
    }
    ensure!(
        total == 0 || data.len() as u64 == total,
        "Download unvollständig, bitte erneut versuchen"
    );
    Ok(data)
}
fn valid_tag(tag: &str) -> bool {
    tag.len() < 40
        && tag.starts_with('v')
        && tag[1..]
            .split('.')
            .all(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
}
pub fn releases() -> Result<Vec<String>> {
    let data = fetch(
        "https://api.github.com/repos/NVIDIA/DLSS/releases?per_page=100",
        5 << 20,
        true,
        &LIMITS,
        &DOWNLOAD,
    )?;
    let list: Vec<serde_json::Value> = serde_json::from_slice(&data)?;
    let mut tags: Vec<_> = list
        .iter()
        .filter_map(|v| v["tag_name"].as_str())
        .filter(|s| valid_tag(s))
        .map(String::from)
        .collect();
    ensure!(
        !tags.is_empty(),
        "Keine veröffentlichten Versionen gefunden"
    );
    tags.sort_by_cached_key(|t| std::cmp::Reverse(version_key(t)));
    Ok(tags)
}
pub fn download(root: &Path, tag: &str, k: usize) -> Result<String> {
    if !valid_tag(tag) || k >= 3 {
        bail!("Ungültige Version")
    }
    let url = format!(
        "https://raw.githubusercontent.com/NVIDIA/DLSS/{tag}/lib/Windows_x86_64/rel/{}",
        NAMES[k]
    );
    let data = fetch(&url, MAX, true, &LIMITS, &DOWNLOAD)?;
    let item = put(root, k, &data, &format!("NVIDIA/DLSS {tag}"))?;
    Ok(format!("{} {} geladen", LABELS[k], item.version))
}
#[test]
fn rejects_fake_payload_and_unsafe_tags() {
    assert!(valid_tag("v310.9.16"));
    assert!(!valid_tag("v0/../../main"));
    assert!(inspect(2, b"MZ").is_err());
}

#[test]
#[ignore = "Network integration with NVIDIA/DLSS on GitHub"]
fn live_catalog() {
    let dir = tempfile::tempdir().unwrap();
    let tags = releases().unwrap();
    assert!(tags.iter().any(|t| t == "v310.9.16"));
    download(dir.path(), "v310.9.16", 2).unwrap();
    assert_eq!(items(dir.path())[0].version, "310.9.16.0");
}

#[test]
fn versions_sort_as_numbers() {
    let mut all = ["310.9.16.0", "310.10.0.0", "3.7.20", "v310.10.1", "2.0", ""];
    all.sort_by_key(|v| std::cmp::Reverse(version_key(v)));
    assert_eq!(
        all,
        ["v310.10.1", "310.10.0.0", "310.9.16.0", "3.7.20", "2.0", ""]
    );
    assert_eq!(version_key("310.9"), version_key("v310.9.0.0"));
}

#[cfg(test)]
mod download {
    use super::*;
    use std::{net::TcpListener, thread, time::Instant};
    /// Sends the parts with a pause before each one.
    fn serve(parts: Vec<Vec<u8>>, pause: Duration) -> String {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/x", l.local_addr().unwrap());
        thread::spawn(move || {
            let (mut s, _) = l.accept().unwrap();
            let mut request = [0; 4096];
            let _ = s.read(&mut request);
            for p in parts {
                if s.write_all(&p).is_err() {
                    return;
                }
                thread::sleep(pause);
            }
        });
        url
    }
    fn head(len: usize) -> Vec<u8> {
        format!("HTTP/1.1 200 OK\r\nContent-Length: {len}\r\n\r\n").into()
    }
    fn get(url: &str, max: u64, stall: u64, p: &Progress) -> Result<Vec<u8>> {
        let limits = Limits {
            connect: Duration::from_secs(5),
            stall: Duration::from_millis(stall),
        };
        fetch(url, max, false, &limits, p)
    }
    #[test]
    fn slow_transfer_finishes_and_reports_progress() {
        let mut parts = vec![head(80)];
        parts.extend((0..8).map(|_| vec![7; 10]));
        let url = serve(parts, Duration::from_millis(150));
        let p = std::sync::Arc::new(Progress::default());
        assert!(p.get().is_none());
        let seen = p.clone();
        let watch = thread::spawn(move || {
            let mut steps = std::collections::BTreeSet::new();
            let start = Instant::now();
            while start.elapsed() < Duration::from_millis(1100) {
                steps.extend(seen.get().filter(|(_, t)| *t == Some(80)).map(|(d, _)| d));
                thread::sleep(Duration::from_millis(10));
            }
            steps
        });
        // The whole transfer takes longer than the stall limit.
        assert_eq!(get(&url, 100, 700, &p).unwrap(), vec![7; 80]);
        assert!(p.get().is_none());
        assert!(watch.join().unwrap().len() >= 3);
    }
    #[test]
    fn silence_size_and_cancel_end_the_transfer() {
        let p = Progress::default();
        let quiet = Duration::from_secs(4);
        let start = Instant::now();
        assert!(get(&serve(vec![head(80)], quiet), 100, 300, &p).is_err());
        assert!(get(&serve(vec![], quiet), 100, 300, &p).is_err());
        assert!(start.elapsed() < Duration::from_secs(3));
        let e = get(&serve(vec![head(101)], quiet), 100, 300, &p).unwrap_err();
        assert!(e.to_string().contains("größer"));
        let endless = [b"HTTP/1.1 200 OK\r\n\r\n".to_vec(), vec![1; 500]].concat();
        let e = get(&serve(vec![endless], Duration::ZERO), 100, 300, &p).unwrap_err();
        assert!(e.to_string().contains("größer"));
        let short = [head(80), vec![1; 10]].concat();
        assert!(get(&serve(vec![short], Duration::ZERO), 100, 300, &p).is_err());
        let mut parts = vec![head(1000)];
        parts.extend((0..20).map(|_| vec![1; 10]));
        let url = serve(parts, Duration::from_millis(100));
        thread::scope(|s| {
            s.spawn(|| {
                // Once data has arrived. A cancel before the start would have no effect.
                for _ in 0..1000 {
                    if p.get().is_some_and(|(done, _)| done > 0) {
                        break;
                    }
                    thread::sleep(Duration::from_millis(5))
                }
                p.cancel()
            });
            let e = get(&url, 2000, 3000, &p).unwrap_err();
            assert_eq!(e.to_string(), "Download abgebrochen");
        });
        assert!(get("http://127.0.0.1:1/x", 1, 300, &p).is_err());
        assert!(fetch("http://127.0.0.1:1/x", 1, true, &LIMITS, &p).is_err());
    }
}
