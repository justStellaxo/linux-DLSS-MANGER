//! Backups whose journal cannot be read. They are shown and never changed.
use crate::{catalog::hash, library::entries, storage};
use anyhow::Result;
use std::{
    fs,
    io::Read,
    path::{Path, PathBuf},
};

/// Holds the checksum of the journal that the user has seen.
const SEEN: &str = "journal.gesehen";

pub struct Damaged {
    /// Backup folder, or the folder of all backups if that is unreadable.
    pub dir: PathBuf,
    /// See `super::title`.
    pub title: String,
    pub reason: String,
    /// Only if the rest of the journal still names it.
    pub game: Option<PathBuf>,
    /// The user has seen it. The game may start and change again.
    pub released: bool,
    bytes: Vec<u8>,
}
impl Damaged {
    pub fn block(&self) -> String {
        format!(
            "Das Protokoll der Sicherung „{}“ für dieses Spiel ist nicht lesbar. Ob ein Wechsel offen ist, lässt sich nicht feststellen. Im DLSS Manager unter „Sicherungen“ ansehen: {}",
            self.title,
            self.dir.display()
        )
    }
}
/// The journal starts with the game folder, so a cut off file often still names it.
fn game(bytes: &[u8]) -> Option<PathBuf> {
    let text = String::from_utf8_lossy(bytes);
    let (_, rest) = text.split_once("\"game\"")?;
    let rest = rest.trim_start().strip_prefix(':')?;
    let mut values = serde_json::Deserializer::from_str(rest).into_iter::<PathBuf>();
    let path = values.next()?.ok()?;
    path.is_absolute().then_some(path)
}
pub fn damaged(data: &Path) -> Vec<Damaged> {
    let root = data.join("backups");
    let folders = super::folders(data);
    let new = |dir: PathBuf, reason: String, bytes: Vec<u8>| {
        let seen = fs::read_to_string(dir.join(SEEN));
        Damaged {
            game: game(&bytes),
            released: seen.is_ok_and(|s| s == hash(&bytes)),
            title: super::title(&dir, &folders),
            dir,
            reason,
            bytes,
        }
    };
    if let Err(e) = fs::read_dir(&root)
        && e.kind() != std::io::ErrorKind::NotFound
    {
        return vec![new(root, format!("Ordner nicht lesbar ({e})"), vec![])];
    }
    let mut all: Vec<_> = entries(&root)
        .filter(|dir| dir.is_dir())
        .filter_map(|dir| {
            let journal = dir.join("journal.json");
            let error = storage::load::<super::Snapshot>(&journal).err()?;
            let missing = journal.symlink_metadata().is_err() && fs::read_dir(&dir).is_ok();
            // The journal is written first. Without one and without copies no swap has begun.
            if missing && !entries(&dir).any(|p| p.extension().is_some_and(|e| e == "bak")) {
                return None;
            }
            let mut bytes = Vec::new();
            if let Ok(f) = crate::library::open_regular(&journal) {
                let _ = f.take(16 << 20).read_to_end(&mut bytes);
            }
            Some(new(dir, format!("{error:#}"), bytes))
        })
        .collect();
    all.sort_by(|a, b| b.dir.cmp(&a.dir));
    all
}
/// Stands in the way of a start or swap of this game.
pub fn damaged_for(data: &Path, root: &Path) -> Option<Damaged> {
    damaged(data).into_iter().find(|d| {
        let same = |g: &PathBuf| g.starts_with(root) || root.starts_with(g);
        !d.released && d.game.as_ref().is_some_and(same)
    })
}
/// Notes next to the journal that the user has seen it. The journal and all copies stay.
pub fn release(data: &Path, dir: &Path) -> Result<String> {
    use anyhow::Context;
    let _guard = super::lock(data)?;
    let all = damaged(data);
    let d = all.iter().find(|d| d.dir == dir);
    let d = d.context("Diese Sicherung ist wieder lesbar oder fehlt")?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    std::io::Write::write_all(&mut tmp, hash(&d.bytes).as_bytes())?;
    tmp.persist(dir.join(SEEN))?;
    Ok("Spiel freigegeben. Protokoll und Sicherungskopien bleiben unverändert.".into())
}
