use crate::{
    elf,
    library::{self, Family, Inventory, NAMES, component, entries, family},
    signature::{self, Signature},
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
pub const LABELS: [&str; NAMES.len()] = [
    "Super Resolution",
    "Ray Reconstruction",
    "Frame Generation",
    "Streamline · Interposer",
    "Streamline · Basis",
    "Streamline · Super Resolution",
    "Streamline · Ray Reconstruction",
    "Streamline · Frame Generation",
    "Streamline · Reflex",
    "Streamline · Latenzmessung",
    "Streamline · Image Scaling",
    "Streamline · DeepDVC",
    "Streamline · DirectSR",
    "Streamline · NvPerf",
    "Super Resolution für Linux-Spiele",
    "Ray Reconstruction für Linux-Spiele",
    "Frame Generation für Linux-Spiele",
];

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Item {
    pub kind: usize,
    pub version: String,
    pub sha: String,
    pub source: String,
    /// `None` until checked, for example in catalogs of earlier versions.
    #[serde(default)]
    pub signature: Option<Signature>,
    /// `signature::REVISION` at the time of the check.
    #[serde(default)]
    pub revision: u32,
    /// The user wants to use the file although NVIDIA's signature was not confirmed.
    #[serde(default)]
    pub accepted: bool,
}
impl Item {
    pub fn path(&self, data: &Path) -> PathBuf {
        data.join("catalog").join(&self.sha).join(NAMES[self.kind])
    }
    /// Why no confirmation of the user can make this file usable.
    pub fn unusable(&self) -> Option<&'static str> {
        let signature = self.signature.as_ref()?;
        match family(self.kind) {
            _ if signature.broken() => {
                Some("Die Signatur ist beschädigt. Die Datei wird nicht eingesetzt.")
            }
            Family::Streamline if !signature.nvidia() => Some(
                "Streamline-Dateien werden nur eingesetzt, wenn NVIDIA sie signiert hat und sie unverändert sind.",
            ),
            Family::Native if *signature == Signature::Unsigned => Some(
                "Dieser Bibliothek fehlt NVIDIAs Signaturabschnitt. Spiele laden sie deshalb nicht.",
            ),
            _ => None,
        }
    }
    /// Origin not confirmed, and the user has not agreed yet.
    pub fn waiting(&self) -> bool {
        !self.accepted
            && self.unusable().is_none()
            && self.signature.as_ref().is_some_and(|s| !s.nvidia())
    }
    /// Why the file must not be put into a game.
    pub fn refusal(&self) -> Option<&'static str> {
        self.unusable().or(self.waiting().then_some(
            "Die Herkunft ist nicht bestätigt. Im Katalog „Trotzdem verwenden“ wählen, wenn du der Quelle vertraust.",
        ))
    }
}
pub fn signature(kind: usize, data: &[u8]) -> Signature {
    if family(kind) != Family::Native {
        return signature::check(data);
    }
    match elf::read(data) {
        Ok(l) if l.signed => Signature::Unchecked(
            "NVIDIA nutzt für Linux ein eigenes Verfahren und hat dafür keine Prüfung veröffentlicht"
                .into(),
        ),
        Ok(_) => Signature::Unsigned,
        Err(e) => Signature::Unchecked(e.to_string()),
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
    ensure!(kind < NAMES.len(), "Unbekannte Komponente");
    if family(kind) == Family::Native {
        let name = elf::read(data)?.soname;
        return match name.strip_prefix(NAMES[kind]).map(|v| v.strip_prefix('.')) {
            Some(Some(v)) if component(Path::new(&name)) == Some(kind) => Ok(v.into()),
            _ => bail!("Dateiname und interner Name der Bibliothek widersprechen sich"),
        };
    }
    let (name, version) = describe_dll(data)?;
    ensure!(
        name.eq_ignore_ascii_case(NAMES[kind]),
        "Dateiname und interner DLL-Typ widersprechen sich"
    );
    Ok(version)
}
/// Internal name and product version.
fn describe_dll(data: &[u8]) -> Result<(String, String)> {
    // Pelite reads all structures in place. Some of them it does not check for their alignment,
    // which a damaged file can break in the headers, the sections and the resources.
    let number = |at: usize, len: usize| {
        let bytes = data.get(at..at.checked_add(len)?)?.iter().rev();
        Some(bytes.fold(0, |n, b| n << 8 | usize::from(*b)))
    };
    let header = number(0x3c, 4).filter(|at| at % 8 == 0);
    let size = header.and_then(|at| number(at.checked_add(20)?, 2));
    ensure!(
        size.is_some_and(|n| n >= 112 && n % 8 == 0),
        "Ungültiges PE-Abbild"
    );
    let pe =
        pelite::PeFile::from_bytes(data).map_err(|_| anyhow::anyhow!("Ungültiges PE-Abbild"))?;
    let mut sections = pe.section_headers().iter();
    let resources = pe.data_directory().get(2);
    ensure!(
        sections.all(|s| s.VirtualAddress % 8 == s.PointerToRawData % 8)
            && resources.is_none_or(|d| d.VirtualAddress % 8 == 0),
        "Ungültiges PE-Abbild"
    );
    ensure!(
        pe.file_header().Machine == 0x8664 && pe.file_header().Characteristics & 0x2000 != 0,
        "Nur x86-64-DLLs"
    );
    let name = pe
        .exports()
        .and_then(|e| e.dll_name())
        .ok()
        .context("DLL-Exportname fehlt")?;
    let v = pe
        .resources()
        .ok()
        .and_then(|r| r.version_info().ok())
        .and_then(|i| i.fixed())
        .context("Produktversion fehlt")?
        .dwProductVersion;
    let version = format!("{}.{}.{}.{}", v.Major, v.Minor, v.Patch, v.Build);
    Ok((name.to_str()?.into(), version))
}
/// Adds version and signature to the files that are only shown.
pub fn describe(inv: &mut Inventory) {
    for f in &mut inv.extras {
        let read = || -> Result<String> {
            ensure!(!f.path.is_symlink(), "Verknüpfung auf eine andere Datei");
            let data = limited(library::open_regular(&f.path)?)?;
            let (_, version) = describe_dll(&data)?;
            Ok(format!("{version} · {}", signature::check(&data).label()))
        };
        f.text = read().unwrap_or_else(|e| e.to_string())
    }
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
        ..Default::default()
    };
    Ok((b, item))
}
/// Adds a file to the catalog. A file with a broken signature is refused.
pub fn store(root: &Path, kind: usize, data: &[u8], source: &str) -> Result<Item> {
    let mut item = Item {
        kind,
        version: inspect(kind, data)?,
        sha: hash(data),
        source: source.into(),
        signature: Some(signature(kind, data)),
        revision: signature::REVISION,
        accepted: false,
    };
    if let Some(why) = item.unusable() {
        let label = item.signature.map(|s| s.label()).unwrap_or_default();
        bail!("{} nicht übernommen. {label}. {why}", NAMES[kind])
    }
    let p = item.path(root);
    let dir = p.parent().unwrap();
    let known = storage::load::<Item>(&dir.join("item.json"));
    item.accepted = known.is_ok_and(|k| k.accepted);
    fs::create_dir_all(dir)?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(data)?;
    tmp.as_file().sync_all()?;
    tmp.persist(&p)?;
    storage::save(&dir.join("item.json"), &item)?;
    Ok(item)
}
/// Test files are unsigned, so this also confirms them like a user would.
#[cfg(test)]
pub fn put(root: &Path, kind: usize, data: &[u8], source: &str) -> Result<Item> {
    let item = store(root, kind, data, source)?;
    accept(root, &item.sha)?;
    stored(root, &item.sha).context("Eintrag fehlt")
}
/// Whether `store` would take this file.
pub fn storable(kind: usize, data: &[u8]) -> bool {
    let item = Item {
        kind,
        signature: Some(signature(kind, data)),
        ..Default::default()
    };
    item.unusable().is_none()
}
/// The entry for this file in the catalog.
pub fn stored(root: &Path, sha: &str) -> Option<Item> {
    if sha.len() != 64 || !sha.bytes().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let dir = root.join("catalog").join(sha);
    let item: Item = storage::load(&dir.join("item.json")).ok()?;
    (item.kind < NAMES.len() && item.sha == sha && item.path(root).is_file()).then_some(item)
}
/// Stores that the user wants to use this file although its origin is not confirmed.
pub fn accept(root: &Path, sha: &str) -> Result<String> {
    let mut item = stored(root, sha).context("Die Datei fehlt im Katalog")?;
    if let Some(why) = item.unusable() {
        bail!(why)
    }
    item.accepted = true;
    let file = item.path(root).with_file_name("item.json");
    storage::save(&file, &item)?;
    Ok(format!(
        "{} {} freigegeben",
        LABELS[item.kind], item.version
    ))
}
/// Entry whose signature was never checked, or by an older check.
pub fn outdated(item: &Item) -> bool {
    item.signature.is_none() || item.revision != signature::REVISION
}
/// Checks the signatures of entries from earlier versions of the manager.
pub fn refresh(root: &Path) -> Result<String> {
    let mut count = 0;
    for mut item in items(root).into_iter().filter(outdated) {
        let path = item.path(root);
        let data = library::open_regular(&path).map(limited);
        item.signature = Some(match data {
            Ok(Ok(b)) if hash(&b) == item.sha => signature(item.kind, &b),
            _ => Signature::Broken("die Datei im Katalog ist beschädigt oder nicht lesbar".into()),
        });
        item.revision = signature::REVISION;
        storage::save(&path.with_file_name("item.json"), &item)?;
        count += 1
    }
    Ok(format!("Signaturen von {count} Dateien im Katalog geprüft"))
}
/// Checks the content itself, because the stored result may be old or edited.
pub fn ensure_usable(root: &Path, kind: usize, sha: &str, data: &[u8]) -> Result<()> {
    let item = Item {
        kind,
        signature: Some(signature(kind, data)),
        accepted: stored(root, sha).is_some_and(|i| i.accepted),
        ..Default::default()
    };
    match item.refusal() {
        Some(why) => bail!("{} {why}", LABELS[kind]),
        None => Ok(()),
    }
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
        .filter_map(|d| stored(root, d.file_name()?.to_str()?))
        .collect();
    all.sort_by_cached_key(|i| (std::cmp::Reverse(version_key(&i.version)), i.kind));
    all
}
/// Developer versions and other processors, as they lie next to the right files in NVIDIA's archives.
fn other_variant(path: &Path) -> bool {
    path.parent().into_iter().flatten().any(|dir| {
        let dir = dir.to_string_lossy().to_lowercase();
        ["dev", "development"].contains(&dir.as_str())
            || dir.contains("arm64")
            || dir.contains("aarch64")
    })
}
/// Known files in an archive. Each one occurs once.
fn unpack(
    archive: &mut zip::ZipArchive<impl Read + std::io::Seek>,
    wanted: impl Fn(&Path) -> bool,
) -> Result<Vec<(usize, Vec<u8>)>> {
    ensure!(archive.len() <= 10_000, "Zu viele Archiveinträge");
    let mut found: Vec<(usize, Vec<u8>)> = Vec::new();
    let mut total = 0;
    let names: Vec<_> = (0..archive.len())
        .filter_map(|n| {
            let name = archive.name_for_index(n)?.ok()?;
            let path = PathBuf::from(&*name);
            (!name.contains("..") && wanted(&path) && !other_variant(&path))
                .then(|| Some((n, component(&path)?)))?
        })
        .collect();
    for (n, k) in names {
        ensure!(
            !found.iter().any(|(i, _)| *i == k),
            "Mehrere Varianten im Archiv. Eine Datei einzeln auswählen."
        );
        let b = limited(archive.by_index(n)?)?;
        total += b.len();
        ensure!(total <= 1 << 30, "Archiv enthält mehr als 1 GiB");
        inspect(k, &b)?;
        found.push((k, b))
    }
    ensure!(!found.is_empty(), "Keine bekannte NVIDIA-Datei enthalten");
    Ok(found)
}
/// What the user still has to do.
fn next_step(items: &[Item]) -> &'static str {
    if items.iter().any(Item::waiting) {
        ". Die Herkunft ist nicht bestätigt, bitte im Katalog ansehen"
    } else {
        ""
    }
}
pub fn import(root: &Path, file: &Path) -> Result<String> {
    if file
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("zip"))
    {
        let mut archive = zip::ZipArchive::new(fs::File::open(file)?)?;
        let found = unpack(&mut archive, |_| true)?;
        for (k, b) in &found {
            // Nothing is stored if one file is refused.
            let signature = signature(*k, b);
            ensure!(!signature.broken(), "{} · {}", NAMES[*k], signature.label())
        }
        let items = found
            .iter()
            .map(|(k, b)| store(root, *k, b, "Lokales ZIP"))
            .collect::<Result<Vec<_>>>()?;
        Ok(format!(
            "{} Komponenten importiert{}",
            items.len(),
            next_step(&items)
        ))
    } else {
        let (data, item) = read(file)?;
        let item = store(root, item.kind, &data, "Lokale Datei")?;
        Ok(format!(
            "{} {} importiert{}",
            LABELS[item.kind],
            item.version,
            next_step(std::slice::from_ref(&item))
        ))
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
fn agent(https: bool, limits: &Limits) -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(https)
        .timeout_resolve(Some(limits.connect))
        .timeout_connect(Some(limits.connect))
        .timeout_recv_response(Some(limits.stall))
        .timeout_per_read(Some(limits.stall))
        .timeout_per_write(Some(limits.stall))
        .build()
        .into()
}
fn refused(e: ureq::Error) -> anyhow::Error {
    match e {
        ureq::Error::StatusCode(404) => {
            anyhow::anyhow!("NVIDIA bietet diese Datei in der gewählten Version nicht an")
        }
        e => anyhow::Error::from(e)
            .context("Verbindung fehlgeschlagen. Internetverbindung prüfen und erneut versuchen"),
    }
}
fn fetch(
    url: &str,
    max: u64,
    https: bool,
    limits: &Limits,
    progress: &Progress,
) -> Result<Vec<u8>> {
    let _running = progress.start();
    let mut response = agent(https, limits)
        .get(url)
        .header("User-Agent", "Linux-DLSS-Manager")
        // Compressed transfers would make the progress differ from the announced size.
        .header("Accept-Encoding", "identity")
        .call()
        .map_err(refused)?;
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
pub const DLSS: &str = "NVIDIA/DLSS";
pub const STREAMLINE: &str = "NVIDIA-RTX/Streamline";
/// Published versions of one of the two projects, newest first.
pub fn releases(project: &str) -> Result<Vec<String>> {
    let data = fetch(
        &format!("https://api.github.com/repos/{project}/releases?per_page=100"),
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
/// Loads one file of NVIDIA/DLSS.
pub fn download(root: &Path, tag: &str, k: usize) -> Result<String> {
    ensure!(
        valid_tag(tag) && k < NAMES.len() && family(k) != Family::Streamline,
        "Ungültige Version"
    );
    let place = match family(k) {
        Family::Native => format!("Linux_x86_64/rel/{}.{}", NAMES[k], &tag[1..]),
        _ => format!("Windows_x86_64/rel/{}", NAMES[k]),
    };
    let url = format!("https://raw.githubusercontent.com/{DLSS}/{tag}/lib/{place}");
    let data = fetch(&url, MAX, true, &LIMITS, &DOWNLOAD)?;
    let item = store(root, k, &data, &format!("{DLSS} {tag}"))?;
    Ok(format!(
        "{} {} geladen{}",
        LABELS[k],
        item.version,
        next_step(std::slice::from_ref(&item))
    ))
}
/// Loads all Streamline files of a release from its archive, without the rest of the archive.
pub fn download_streamline(root: &Path, tag: &str) -> Result<String> {
    ensure!(valid_tag(tag), "Ungültige Version");
    let _running = DOWNLOAD.start();
    let url =
        format!("https://github.com/{STREAMLINE}/releases/download/{tag}/streamline-sdk-{tag}.zip");
    let remote = remote::Remote::open(&url, true, &LIMITS, &DOWNLOAD)?;
    let mut archive = zip::ZipArchive::new(remote).context("Archiv nicht lesbar")?;
    let found = unpack(&mut archive, |p| {
        component(p).is_some_and(|k| family(k) == Family::Streamline) && p.starts_with("bin/x64")
    })?;
    let mut versions = std::collections::BTreeSet::new();
    for (k, b) in &found {
        let signature = signature(*k, b);
        ensure!(signature.nvidia(), "{} · {}", NAMES[*k], signature.label());
        versions.insert(inspect(*k, b)?);
    }
    ensure!(
        versions.len() == 1,
        "Die Dateien im Archiv haben verschiedene Versionen"
    );
    for (k, b) in &found {
        store(root, *k, b, &format!("{STREAMLINE} {tag}"))?;
    }
    Ok(format!(
        "Streamline {} geladen · {} Dateien",
        versions.first().unwrap(),
        found.len()
    ))
}
mod remote;
pub mod usage;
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
    let tags = releases(DLSS).unwrap();
    assert!(tags.iter().any(|t| t == "v310.9.16"));
    download(dir.path(), "v310.9.16", 2).unwrap();
    download(dir.path(), "v310.9.16", 16).unwrap();
    let all = items(dir.path());
    assert_eq!(all[0].version, "310.9.16.0");
    assert!(all[0].refusal().is_none());
    assert_eq!(
        (all[1].version.as_str(), all[1].waiting()),
        ("310.9.16", true)
    );
    let e = download(dir.path(), "v2.3.2", 14).unwrap_err().to_string();
    assert!(e.contains("nicht an"), "{e}");
}
#[test]
#[ignore = "Network integration with NVIDIA-RTX/Streamline on GitHub"]
fn live_streamline() {
    use crate::swap::{self, Change};
    let tmp = tempfile::tempdir().unwrap();
    let (data, game) = (tmp.path().join("data"), tmp.path().join("game"));
    fs::create_dir_all(&game).unwrap();
    let tags = releases(STREAMLINE).unwrap();
    for tag in [&tags[0], tags.last().unwrap()] {
        println!("{}", download_streamline(&data, tag).unwrap());
    }
    let all = items(&data);
    assert_eq!(all.len(), 22);
    assert!(all.iter().all(|i| i.refusal().is_none()));
    // A game with the oldest set gets the newest one.
    let changes: Vec<_> = (3..14)
        .map(|kind| {
            let mut same = all.iter().filter(|i| i.kind == kind);
            let (new, old) = (same.next().unwrap(), same.next().unwrap());
            let path = game.join(NAMES[kind]);
            fs::copy(old.path(&data), &path).unwrap();
            Change {
                before: read(&path).unwrap().1,
                after: new.clone(),
                path,
            }
        })
        .collect();
    let guard = swap::lock(&data).unwrap();
    assert!(swap::apply(&guard, &data, &game, &changes[1..]).is_err());
    let dir = swap::apply(&guard, &data, &game, &changes).unwrap();
    drop(guard);
    let holds = |sha: fn(&Change) -> &String| {
        let mut all = changes.iter();
        all.all(|c| read(&c.path).unwrap().1.sha == *sha(c))
    };
    assert!(holds(|c| &c.after.sha));
    swap::restore(&data, &dir).unwrap();
    assert!(holds(|c| &c.before.sha));
}

#[test]
fn imports_the_right_files_of_an_archive() {
    use crate::{
        signature::testca::{Style, sign},
        testpe::dll,
    };
    let dir = tempfile::tempdir().unwrap();
    let zip = |files: &[(&str, &[u8])]| {
        let path = dir.path().join("sdk.zip");
        let mut zip = zip::ZipWriter::new(fs::File::create(&path).unwrap());
        for (name, data) in files {
            zip.start_file(*name, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(data).unwrap();
        }
        zip.finish().unwrap();
        import(dir.path(), &path)
    };
    let good = sign(dll(NAMES[4], [2, 10, 0, 0], b""), &Style::default());
    let unsigned = dll(NAMES[0], [310, 1, 0, 0], b"");
    let text = zip(&[
        ("bin/x64/sl.common.dll", &good),
        ("bin/x64/development/sl.common.dll", b"x"),
        ("lib/Windows_aarch64/rel/nvngx_dlss.dll", b"x"),
        ("lib/Windows_x86_64/dev/nvngx_dlss.dll", b"x"),
        ("lib/Windows_x86_64/rel/nvngx_dlss.dll", &unsigned),
    ])
    .unwrap();
    assert!(
        text.contains("2 Komponenten") && text.contains("nicht bestätigt"),
        "{text}"
    );
    let all = items(dir.path());
    assert_eq!(all.iter().map(|i| i.kind).collect::<Vec<_>>(), [0, 4]);
    assert!(all[0].waiting() && all[1].refusal().is_none());
    let two = [
        ("a/nvngx_dlss.dll", &unsigned[..]),
        ("b/nvngx_dlss.dll", &unsigned),
    ];
    assert!(zip(&two).is_err() && zip(&[("a.txt", b"x")]).is_err());
    let mut bad = sign(dll(NAMES[1], [310, 2, 0, 0], b""), &Style::default());
    bad[0x300] ^= 1;
    let other = dll(NAMES[2], [310, 2, 0, 0], b"");
    let e = zip(&[(NAMES[2], &other), (NAMES[1], &bad)])
        .unwrap_err()
        .to_string();
    assert!(e.contains("Signatur beschädigt"), "{e}");
    assert_eq!(items(dir.path()).len(), 2);
}

#[test]
fn damaged_headers_are_refused() {
    let kind = 0;
    let name = NAMES[kind];
    let good = crate::testpe::dll(name, [3, 7, 0, 0], b"");
    assert!(inspect(kind, &good).is_ok());
    let pe = u32::from_le_bytes(good[0x3c..0x40].try_into().unwrap()) as usize;
    for size in [0, 1, 96, 108, 113, 114, 241, 250, 0xfffe, 0xffff_u16] {
        let mut bad = good.clone();
        bad[pe + 20..pe + 22].copy_from_slice(&size.to_le_bytes());
        assert!(inspect(kind, &bad).is_err(), "{size}");
    }
    let mut seed = 0x2545_f491_4f6c_dd1d_u64;
    let mut random = |max: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % max as u64) as usize
    };
    for _ in 0..50_000 {
        let mut bad = good.clone();
        for _ in 0..=random(4) {
            let at = random(good.len().min(0x600));
            bad[at] = random(256) as u8
        }
        bad.truncate(good.len() - random(4) / 3 * random(good.len()));
        let _ = inspect(kind, &bad);
        let _ = signature(kind, &bad);
    }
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
