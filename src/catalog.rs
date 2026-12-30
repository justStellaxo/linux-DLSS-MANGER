use crate::{
    library::{NAMES, component, entries},
    storage,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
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
    let b = limited(fs::File::open(p)?)?;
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
    all.sort_by(|a, b| b.version.cmp(&a.version));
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
fn fetch(url: &str, max: u64) -> Result<Vec<u8>> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_global(Some(Duration::from_secs(120)))
        .build()
        .into();
    Ok(agent
        .get(url)
        .header("User-Agent", "Linux-DLSS-Manager")
        .call()?
        .body_mut()
        .with_config()
        .limit(max)
        .read_to_vec()?)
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
    )?;
    let list: Vec<serde_json::Value> = serde_json::from_slice(&data)?;
    let tags: Vec<_> = list
        .iter()
        .filter_map(|v| v["tag_name"].as_str())
        .filter(|s| valid_tag(s))
        .map(String::from)
        .collect();
    ensure!(
        !tags.is_empty(),
        "Keine veröffentlichten Versionen gefunden"
    );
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
    let data = fetch(&url, MAX)?;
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
