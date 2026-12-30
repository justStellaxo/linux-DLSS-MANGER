use anyhow::{Context, Result};
use std::path::PathBuf;

/// An acquired file lock. Closing the file is not enough to release it: a program that another
/// thread is just starting holds a copy of the descriptor until its `exec`.
pub struct Lock(pub std::fs::File);
impl Drop for Lock {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

pub fn directory() -> Result<PathBuf> {
    let dirs = directories::BaseDirs::new().context("Kein Benutzerverzeichnis verfügbar")?;
    let root = dirs.data_local_dir().join("dlss-manager");
    std::fs::create_dir_all(&root)
        .with_context(|| format!("Datenverzeichnis {}", root.display()))?;
    Ok(root)
}

pub fn save(path: &std::path::Path, value: &impl serde::Serialize) -> Result<()> {
    use std::io::Write;
    let parent = path.parent().context("Kein Zielverzeichnis")?;
    std::fs::create_dir_all(parent)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    serde_json::to_writer_pretty(&mut tmp, value)?;
    tmp.flush()?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    std::fs::File::open(parent)?.sync_all()?;
    Ok(())
}

pub fn load<T: serde::de::DeserializeOwned>(path: &std::path::Path) -> Result<T> {
    let file = std::fs::File::open(path)?;
    Ok(serde_json::from_reader(file)?)
}
/// Copies `path` to `target` unless an earlier copy is already there.
pub fn keep_copy(path: &std::path::Path, target: &std::path::Path) -> Result<()> {
    let parent = target.parent().context("Kein Zielverzeichnis")?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    std::io::copy(&mut std::fs::File::open(path)?, &mut tmp)?;
    tmp.as_file().sync_all()?;
    match tmp.persist_noclobber(target) {
        Err(e) if e.error.kind() != std::io::ErrorKind::AlreadyExists => Err(e.error.into()),
        _ => Ok(()),
    }
}
#[test]
fn roundtrip_and_replace() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("profiles/file.json");
    save(&p, &vec![1, 2]).unwrap();
    save(&p, &vec![3]).unwrap();
    assert_eq!(load::<Vec<u8>>(&p).unwrap(), vec![3]);
}
