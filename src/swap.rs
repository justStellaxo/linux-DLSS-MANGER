use crate::{
    catalog::{self, Item, hash},
    library::{self, component, entries},
    storage,
};
use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Write,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

#[derive(Clone, Debug)]
pub struct Change {
    pub path: PathBuf,
    pub before: Item,
    pub after: Item,
}
#[derive(Clone, Serialize, Deserialize)]
struct Row {
    relative: PathBuf,
    old: String,
    new: String,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Snapshot {
    pub game: PathBuf,
    pub state: String,
    rows: Vec<Row>,
}
impl Snapshot {
    pub fn files(&self) -> String {
        self.rows
            .iter()
            .map(|r| r.relative.display().to_string())
            .collect::<Vec<_>>()
            .join("\n")
    }
}
pub fn snapshots(data: &Path) -> Vec<(PathBuf, Snapshot)> {
    let mut list: Vec<_> = entries(&data.join("backups"))
        .filter_map(|dir| {
            let s = storage::load(&dir.join("journal.json")).ok()?;
            Some((dir, s))
        })
        .collect();
    list.sort_by(|a, b| b.0.cmp(&a.0));
    list
}
fn validate(game: &Path, p: &Path) -> Result<()> {
    ensure!(
        game.is_absolute()
            && game.parent().is_some()
            && p.starts_with(game)
            && p.canonicalize()? == p
            && component(p).is_some(),
        "Unsicheres DLL-Ziel"
    );
    let m = p.symlink_metadata()?;
    ensure!(
        m.is_file() && m.nlink() == 1 && !m.permissions().readonly(),
        "Keine einzeln beschreibbare Datei"
    );
    Ok(())
}
fn lock(data: &Path, game: &Path) -> Result<fs::File> {
    let f = fs::File::create(data.join("operation.lock"))?;
    f.try_lock().context("Eine Änderung läuft bereits")?;
    ensure!(
        game.canonicalize()? == game && !data.canonicalize()?.starts_with(game),
        "Ungültiger Spielordner"
    );
    ensure!(
        !crate::runtime::active(game),
        "Geladene Spieldateien gefunden. Spiel schließen."
    );
    for proc in entries(Path::new("/proc")) {
        if !proc
            .file_name()
            .unwrap_or_default()
            .as_encoded_bytes()
            .iter()
            .all(u8::is_ascii_digit)
        {
            continue;
        }
        if ["cwd", "exe"]
            .iter()
            .any(|k| fs::read_link(proc.join(k)).is_ok_and(|p| p.starts_with(game)))
            || entries(&proc.join("fd"))
                .any(|fd| fs::read_link(fd).is_ok_and(|p| p.starts_with(game)))
        {
            bail!("Spielordner wird verwendet. Spiel und offene Dateien schließen.")
        }
    }
    Ok(f)
}
fn atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let dir = path.parent().context("Ordner fehlt")?;
    let mut tmp = tempfile::NamedTempFile::new_in(dir)?;
    tmp.write_all(bytes)?;
    if path.exists() {
        tmp.as_file()
            .set_permissions(path.metadata()?.permissions())?
    }
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    fs::File::open(dir)?.sync_all()?;
    Ok(())
}
fn check(game: &Path, p: &Path, sha: &str) -> Result<()> {
    validate(game, p)?;
    ensure!(
        hash(&catalog::limited(fs::File::open(p)?)?) == sha,
        "{} hat sich geändert. Vorgang abgebrochen.",
        p.display()
    );
    Ok(())
}
fn restore_inner(dir: &Path, s: &mut Snapshot) -> Result<()> {
    let mut todo = vec![];
    for (n, row) in s.rows.iter().enumerate() {
        ensure!(
            row.relative
                .components()
                .all(|c| matches!(c, std::path::Component::Normal(_))),
            "Ungültiger Sicherungspfad"
        );
        let p = s.game.join(&row.relative);
        validate(&s.game, &p)?;
        let current = hash(&catalog::limited(fs::File::open(&p)?)?);
        if current == row.old {
            continue;
        }
        ensure!(
            current == row.new,
            "Spielupdate oder fremde Änderung an {}. Wiederherstellung gestoppt.",
            p.display()
        );
        let b = catalog::limited(fs::File::open(dir.join(format!("{n}.bak")))?)?;
        ensure!(hash(&b) == row.old, "Sicherung beschädigt");
        catalog::inspect(component(&p).unwrap(), &b)?;
        todo.push((p, b, row));
    }
    s.state = "Wiederherstellung läuft".into();
    storage::save(&dir.join("journal.json"), s)?;
    for (p, b, row) in todo {
        check(&s.game, &p, &row.new)?;
        atomic(&p, &b)?;
        check(&s.game, &p, &row.old)?;
    }
    s.state = "Wiederhergestellt".into();
    storage::save(&dir.join("journal.json"), s)
}
pub fn restore(data: &Path, dir: &Path) -> Result<String> {
    ensure!(
        dir.canonicalize()?.parent() == Some(data.join("backups").canonicalize()?.as_path()),
        "Ungültige Sicherung"
    );
    let mut s: Snapshot = storage::load(&dir.join("journal.json"))?;
    let _lock = lock(data, &s.game)?;
    ensure!(
        s.state != "Wiederhergestellt",
        "Sicherung bereits angewendet"
    );
    restore_inner(dir, &mut s)?;
    Ok("Vorheriger Stand wiederhergestellt".into())
}
pub fn apply(data: &Path, game: &Path, changes: &[Change]) -> Result<String> {
    let _lock = lock(data, game)?;
    let inv = library::inventory(game);
    ensure!(
        !inv.incomplete && inv.protected.is_empty(),
        "Schutzmerkmale oder unvollständiger Scan"
    );
    ensure!(!changes.is_empty(), "Keine Änderungen");
    ensure!(
        !snapshots(data)
            .iter()
            .any(|(_, s)| s.game == game && s.state.contains("läuft")),
        "Offene Sicherung zuerst wiederherstellen"
    );
    let mut rows = Vec::new();
    let mut payloads = Vec::new();
    let mut total_bytes = 0_u64;
    for change in changes {
        let p = &change.path;
        validate(game, p)?;
        ensure!(
            inv.dlls.contains(p)
                && component(p) == Some(change.after.kind)
                && change.before.kind == change.after.kind,
            "DLL-Typ oder Pfad stimmt nicht"
        );
        ensure!(
            !rows.iter().any(|r: &Row| game.join(&r.relative) == *p),
            "Doppeltes Ziel"
        );
        total_bytes += p.metadata()?.len() + change.after.path(data).metadata()?.len();
        ensure!(
            total_bytes <= 1024 * 1024 * 1024,
            "Mehr als 1 GiB. Den Wechsel auf mehrere Gruppen aufteilen."
        );
        let (old, before) = catalog::read(p)?;
        let (new, after) = catalog::read(&change.after.path(data))?;
        ensure!(
            before.sha == change.before.sha
                && after.sha == change.after.sha
                && before.sha != after.sha,
            "Geänderte oder identische DLL. Neu prüfen."
        );
        rows.push(Row {
            relative: p.strip_prefix(game)?.into(),
            old: before.sha,
            new: after.sha,
        });
        payloads.push((old, new));
    }
    let dir = data.join("backups").join(
        chrono::Utc::now()
            .format("%Y-%m-%d_%H-%M-%S_%f")
            .to_string(),
    );
    fs::create_dir_all(&dir)?;
    for (i, (b, _)) in payloads.iter().enumerate() {
        let backup = dir.join(format!("{i}.bak"));
        atomic(&backup, b)?;
        ensure!(
            hash(&catalog::limited(fs::File::open(&backup)?)?) == rows[i].old,
            "Sicherung konnte nicht verifiziert werden"
        );
        let before = &changes[i].before;
        if !before.path(data).exists() {
            catalog::put(data, before.kind, b, "Spielinstallation")?;
        }
    }
    let mut s = Snapshot {
        game: game.into(),
        state: "Wechsel läuft".into(),
        rows,
    };
    let journal = dir.join("journal.json");
    storage::save(&journal, &s)?;
    let result = (|| -> Result<()> {
        for (row, (_, new)) in s.rows.iter().zip(payloads) {
            let path = game.join(&row.relative);
            check(game, &path, &row.old)?;
            atomic(&path, &new)?;
            check(game, &path, &row.new)?;
        }
        s.state = "Angewendet".into();
        storage::save(&journal, &s)
    })();
    if let Err(e) = result {
        restore_inner(&dir, &mut s)
            .with_context(|| format!("Wechsel fehlgeschlagen ({e}). Sicherung prüfen"))?;
        bail!("Änderung zurückgenommen · {e}")
    }
    Ok(format!("{} DLLs gewechselt und gesichert", changes.len()))
}
#[test]
fn rejects_symlink_and_outside() {
    let t = tempfile::tempdir().unwrap();
    let game = t.path().join("game");
    fs::create_dir(&game).unwrap();
    let p = t.path().join("nvngx_dlss.dll");
    fs::write(&p, "x").unwrap();
    let alias = game.join("nvngx_dlss.dll");
    std::os::unix::fs::symlink(&p, &alias).unwrap();
    assert!(validate(&game, &p).is_err());
    assert!(validate(&game, &alias).is_err());
}
#[test]
#[ignore = "Needs a directory with genuine NVIDIA SR, RR and FG DLLs. Never executes them."]
fn real_dll_transaction() {
    let source = PathBuf::from(std::env::var_os("DLSS_TEST_DLLS").unwrap());
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("data");
    let game = tmp.path().join("game");
    fs::create_dir(&game).unwrap();
    let mut changes = Vec::new();
    for (kind, name) in library::NAMES.iter().enumerate() {
        let path = game.join(name);
        let (mut original, before) = catalog::read(&source.join(name)).unwrap();
        println!("{name} {}", before.version);
        assert!(catalog::inspect((kind + 1) % 3, &original).is_err());
        fs::write(&path, &original).unwrap();
        // Non-executable test fixture with distinct trailing data.
        original.extend_from_slice(b"fixture");
        let after = catalog::put(&data, kind, &original, "Test").unwrap();
        changes.push(Change {
            path,
            before,
            after,
        })
    }
    fs::create_dir(game.join("BattlEye")).unwrap();
    assert!(apply(&data, &game, &changes).is_err());
    fs::remove_dir(game.join("BattlEye")).unwrap();
    let mut wrong = changes[2].clone();
    wrong.after = changes[0].after.clone();
    assert!(apply(&data, &game, &[wrong]).is_err());
    apply(&data, &game, &changes).unwrap();
    let (dir, mut snapshot) = snapshots(&data).pop().unwrap();
    assert_eq!(catalog::items(&data).len(), 6);
    fs::write(&changes[1].path, b"update").unwrap();
    assert!(restore(&data, &dir).is_err());
    check(&game, &changes[0].path, &changes[0].after.sha).unwrap();
    fs::copy(dir.join("1.bak"), &changes[1].path).unwrap();
    snapshot.state = "Wechsel läuft".into();
    storage::save(&dir.join("journal.json"), &snapshot).unwrap();
    restore(&data, &dir).unwrap();
    for c in changes {
        check(&game, &c.path, &c.before.sha).unwrap()
    }
}
