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
    use std::io::ErrorKind::{NotFound, PermissionDenied};
    let bytes = std::fs::read(path).map_err(|e| {
        let why = match e.kind() {
            NotFound => "Die Datei fehlt",
            PermissionDenied => "Für die Datei fehlen die Leserechte",
            _ => "Die Datei ist nicht lesbar",
        };
        anyhow::Error::new(e).context(why)
    })?;
    serde_json::from_slice(&bytes).map_err(|e| anyhow::anyhow!(damage(&bytes, &e)))
}
/// Like `load`, but a file that was never written counts as empty.
pub fn load_or_default<T: serde::de::DeserializeOwned + Default>(
    path: &std::path::Path,
) -> Result<T> {
    match path.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(T::default()),
        _ => load(path),
    }
}
/// What is wrong with a file, without the English text of the parser.
fn damage(bytes: &[u8], e: &serde_json::Error) -> String {
    use serde_json::error::Category;
    if bytes.iter().all(|b| *b == 0 || b.is_ascii_whitespace()) {
        return "Die Datei ist leer. Vermutlich wurde das Speichern unterbrochen, etwa durch einen Absturz oder ein volles Laufwerk".into();
    }
    // A cut off file often fails at its content before the parser reaches the end.
    let whole = serde_json::from_slice::<serde::de::IgnoredAny>(bytes).err();
    let e = whole.as_ref().unwrap_or(e);
    let what = match e.classify() {
        Category::Eof => {
            "Die Datei ist unvollständig, ihr Ende fehlt. Vermutlich wurde das Speichern unterbrochen, etwa durch einen Absturz oder ein volles Laufwerk"
        }
        Category::Data => "Der Inhalt der Datei passt nicht zu dieser Version des DLSS Managers",
        _ => "Die Datei ist beschädigt",
    };
    format!("{what} (Zeile {})", e.line())
}
/// Renames an unusable file, so that a new one can take its place. Nothing is deleted.
pub fn set_aside(path: &std::path::Path) -> Result<PathBuf> {
    let time = chrono::Utc::now().format("%Y-%m-%d_%H-%M-%S_%f");
    let target = path.with_extension(format!("{time}.bad"));
    std::fs::rename(path, &target)?;
    Ok(target)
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
#[test]
fn damaged_files_are_explained_in_german() {
    let tmp = tempfile::tempdir().unwrap();
    let p = tmp.path().join("file.json");
    let why = || format!("{:#}", load::<Vec<u8>>(&p).unwrap_err());
    assert!(why().starts_with("Die Datei fehlt"));
    for (content, part) in [
        ("", "ist leer"),
        ("\0\0\0", "ist leer"),
        ("[1,\n2", "unvollständig, ihr Ende fehlt"),
        ("[{\"a\":1},", "unvollständig, ihr Ende fehlt"),
        ("[1,,2]", "ist beschädigt (Zeile 1)"),
        ("{\"a\":1}", "passt nicht zu dieser Version"),
    ] {
        std::fs::write(&p, content).unwrap();
        let text = why();
        assert!(text.contains(part), "{text}");
        let english = ["EOF", "expected", "line", "invalid"];
        assert!(!english.iter().any(|w| text.contains(w)), "{text}");
    }
    let kept = set_aside(&p).unwrap();
    assert!(!p.exists());
    assert_eq!(std::fs::read(kept).unwrap(), b"{\"a\":1}");
}
