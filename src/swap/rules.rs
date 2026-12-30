//! Which files may lie together in a game folder. The sources are named in the manual.
use super::{Change, History, original};
use crate::{
    catalog::{Item, version_key},
    library::{Family, Finding, NAMES, component, family},
};
use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

/// A file before and after a change. Empty checksums mean that there is no file.
#[derive(Clone, Debug)]
pub struct Planned {
    pub path: PathBuf,
    pub kind: usize,
    pub now: String,
    pub original: String,
    pub after: String,
}
impl Planned {
    fn changes(&self) -> bool {
        self.now != self.after
    }
    /// Belongs to the game and stays.
    fn own(&self) -> bool {
        !self.after.is_empty() && self.after == self.original
    }
}
pub fn planned<'a>(
    history: &History,
    installed: impl Iterator<Item = (&'a Path, &'a Item)>,
    changes: &[Change],
) -> Vec<Planned> {
    let mut all: Vec<_> = installed
        .map(|(path, i)| Planned {
            path: path.into(),
            kind: i.kind,
            now: i.sha.clone(),
            original: original(history, path, &i.sha),
            after: i.sha.clone(),
        })
        .collect();
    for c in changes {
        match all.iter_mut().find(|p| p.path == c.path) {
            Some(p) => p.after = c.after.sha.clone(),
            None => all.push(Planned {
                path: c.path.clone(),
                kind: c.after.kind,
                now: c.before.sha.clone(),
                original: String::new(),
                after: c.after.sha.clone(),
            }),
        }
    }
    all
}
type Version<'a> = &'a dyn Fn(usize, &str) -> Option<String>;

pub fn problem(files: &[Planned], extras: &[Finding], version: Version) -> Option<String> {
    let mut groups: BTreeMap<(&Path, usize), Vec<&Planned>> = BTreeMap::new();
    for f in files {
        let group = match family(f.kind) {
            Family::Dlss => continue,
            Family::Streamline => 0,
            Family::Native => f.kind,
        };
        let dir = f.path.parent()?;
        groups.entry((dir, group)).or_default().push(f);
    }
    groups.iter().find_map(|((dir, kind), files)| {
        if !files.iter().any(|f| f.changes()) {
            return None;
        }
        let why = match kind {
            0 => streamline(files, dir, extras, version),
            _ => native(files, version),
        }?;
        Some(format!("{} · {why}", dir.display()))
    })
}
/// All files of the game, or all files of one newer version with the same main version.
fn streamline(
    files: &[&Planned],
    dir: &Path,
    extras: &[Finding],
    version: Version,
) -> Option<String> {
    if files.iter().all(|f| f.after == f.original) {
        return None;
    }
    if let Some(f) = extras.iter().find(|f| {
        let name = f.path.file_name().unwrap_or_default().to_string_lossy();
        f.path.parent() == Some(dir) && name.to_lowercase().starts_with("sl.")
    }) {
        return Some(format!(
            "{} gehört nicht zu den Streamline-Dateien, die NVIDIA veröffentlicht, oder ist eine Verknüpfung. Der Satz lässt sich deshalb nicht vollständig wechseln.",
            f.path.file_name().unwrap_or_default().to_string_lossy()
        ));
    }
    let has = |kind| files.iter().any(|f| f.kind == kind);
    let [interposer, common, reflex, pcl] = [3, 4, 8, 9];
    if !has(interposer) || !has(common) {
        return Some(
            "Hier fehlt sl.interposer.dll oder sl.common.dll. Einzelne Streamline-Dateien werden nicht gewechselt.".into(),
        );
    }
    let key = |kind, sha: &str| version(kind, sha).map(|v| version_key(&v));
    let mut target = None;
    for f in files {
        let Some(after) = key(f.kind, &f.after) else {
            return Some(format!(
                "Die Version von {} ist nicht bekannt.",
                NAMES[f.kind]
            ));
        };
        if target.get_or_insert_with(|| after.clone()) != &after {
            return Some(
                "Streamline-Dateien verschiedener Versionen passen nicht zusammen. Für alle Dateien dieselbe Version wählen.".into(),
            );
        }
    }
    let target = target?;
    for f in files {
        let Some(own) = key(f.kind, &f.original) else {
            return Some(format!(
                "Die ursprüngliche Version von {} ist nicht bekannt. Zuerst zum Original zurückkehren.",
                NAMES[f.kind]
            ));
        };
        if own.first().is_none_or(|main| *main < 2) || own.first() != target.first() {
            return Some(
                "Streamline 1 und 2 haben verschiedene Schnittstellen. Ein Wechsel ist nur innerhalb derselben Hauptversion ab 2 möglich.".into(),
            );
        }
        if own > target {
            return Some("Eine ältere Version als die des Spiels wird nicht eingesetzt.".into());
        }
        if f.kind == reflex && !has(pcl) && own < [2, 3].into() {
            return Some(
                "Das Spiel nutzt Streamline vor 2.3. Seitdem gehört sl.pcl.dll dazu, die hier fehlt.".into(),
            );
        }
    }
    None
}
/// The game's own library stays. A newer one lies next to it, and NVIDIA's loader takes the newest.
fn native(files: &[&Planned], version: Version) -> Option<String> {
    let after: Vec<_> = files.iter().filter(|f| !f.after.is_empty()).collect();
    if !after.iter().any(|f| f.own()) {
        return Some(
            "Die Bibliothek des Spiels fehlt. Zuerst die Spieldateien im Launcher prüfen lassen."
                .into(),
        );
    }
    for f in files.iter().filter(|f| f.changes()) {
        if f.after.is_empty() {
            if !f.original.is_empty() {
                return Some("Bibliotheken des Spiels werden nicht entfernt.".into());
            }
            continue;
        }
        if !f.now.is_empty() {
            return Some("Bibliotheken nativer Spiele werden nicht überschrieben. Eine neue Version kommt mit eigenem Dateinamen dazu.".into());
        }
        let Some(own) = version(f.kind, &f.after) else {
            return Some("Die gewählte Version ist nicht bekannt.".into());
        };
        if f.path.file_name() != Some(format!("{}.{own}", NAMES[f.kind]).as_ref()) {
            return Some("Dateiname und Version der Bibliothek passen nicht zusammen.".into());
        }
        let newest = after.iter().filter(|o| o.path != f.path).all(|o| {
            version(o.kind, &o.after).is_some_and(|v| version_key(&v) < version_key(&own))
        });
        if !newest {
            return Some(format!(
                "Version {own} ist nicht neuer als die vorhandene Bibliothek. Das Spiel würde sie nicht laden."
            ));
        }
    }
    None
}
/// Where a newer library goes for a game that brings `installed`.
pub fn place(installed: &Path, item: &Item) -> Option<PathBuf> {
    (component(installed) == Some(item.kind) && family(item.kind) == Family::Native)
        .then(|| installed.with_file_name(format!("{}.{}", NAMES[item.kind], item.version)))
}
/// Libraries that a profile asks for and that are not in the game yet.
pub fn addition(path: &Path, sha: &str, installed: &[&Path], catalog: &[Item]) -> Option<Change> {
    let kind = component(path)?;
    let after = catalog.iter().find(|i| i.kind == kind && i.sha == sha)?;
    let fits = |p: &&Path| place(p, after).as_deref() == Some(path);
    installed.iter().any(fits).then(|| Change {
        path: path.into(),
        before: Item {
            kind,
            ..Default::default()
        },
        after: after.clone(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Checksums are written as versions here.
    fn check(files: &[(&str, &str, &str, &str)], extras: &[&str]) -> Option<String> {
        let files: Vec<_> = files
            .iter()
            .map(|(name, now, original, after)| Planned {
                path: Path::new("/g").join(name),
                kind: component(Path::new(name)).unwrap(),
                now: (*now).into(),
                original: (*original).into(),
                after: (*after).into(),
            })
            .collect();
        let extras: Vec<_> = extras
            .iter()
            .map(|p| Finding {
                path: p.into(),
                text: String::new(),
            })
            .collect();
        problem(&files, &extras, &|_, sha| {
            (sha != "?").then(|| sha.to_owned())
        })
    }
    const I: &str = "sl.interposer.dll";
    const C: &str = "sl.common.dll";
    #[track_caller]
    fn refused(files: &[(&str, &str, &str, &str)], extras: &[&str], part: &str) {
        let why = check(files, extras).expect("refused");
        assert!(why.contains(part), "{why}");
    }
    #[test]
    fn streamline_only_as_a_complete_set() {
        let up = [(I, "2.7", "2.7", "2.10"), (C, "2.7", "2.7", "2.10.0.0")];
        assert_eq!(
            check(&up, &["/g/nvngx_dlssnr.dll", "/g/x/sl.nrd.dll"]),
            None
        );
        refused(&up, &["/g/SL.nrd.dll"], "SL.nrd.dll");
        refused(&up[..1], &[], "fehlt");
        let mixed = [up[0], (C, "2.7", "2.7", "2.7")];
        refused(&mixed, &[], "verschiedener Versionen");
        // Another folder with an unchanged set has no say.
        let other = [up[0], up[1], ("x/sl.common.dll", "2.4", "2.4", "2.4")];
        assert_eq!(check(&other, &[]), None);
    }
    #[test]
    fn streamline_versions_that_do_not_fit() {
        let all = |now, original, after| [(I, now, original, after), (C, now, original, after)];
        refused(&all("1.5", "1.5", "2.10"), &[], "Hauptversion");
        refused(&all("2.7", "2.7", "3.0"), &[], "Hauptversion");
        refused(&all("2.9", "2.9", "2.7"), &[], "ältere");
        refused(&all("2.9", "2.7", "?"), &[], "nicht bekannt");
        refused(&all("2.9", "?", "2.10"), &[], "ursprüngliche");
        // Back to the game's files is always possible, also if they do not match each other.
        let back = [(I, "2.9", "1.5", "1.5"), (C, "2.9", "?", "?")];
        assert_eq!(check(&back, &["/g/sl.nrd.dll"]), None);
        let old = |v| {
            [
                all(v, v, "2.10")[0],
                (C, v, v, "2.10"),
                ("sl.reflex.dll", v, v, "2.10"),
            ]
        };
        refused(&old("2.2"), &[], "sl.pcl.dll");
        assert_eq!(check(&old("2.4"), &[]), None);
    }
    #[test]
    fn native_libraries_are_only_added() {
        const OLD: &str = "libnvidia-ngx-dlss.so.3.7.10";
        const NEW: &str = "libnvidia-ngx-dlss.so.310.9.16";
        let old = (OLD, "3.7.10", "3.7.10", "3.7.10");
        let new = (NEW, "", "", "310.9.16");
        assert_eq!(check(&[old, new], &[]), None);
        assert_eq!(check(&[old, (NEW, "310.9.16", "", "")], &[]), None);
        refused(&[new], &[], "fehlt");
        refused(&[(NEW, "310.9.16", "", "")], &[], "fehlt");
        refused(&[old, (NEW, "", "", "310.9.0")], &[], "Dateiname");
        refused(&[(OLD, "3.7.10", "3.7.10", ""), new], &[], "fehlt");
        let two = ("libnvidia-ngx-dlss.so.4", "4", "4", "4");
        refused(&[two, (OLD, "3.7.10", "3.7.10", "")], &[], "nicht entfernt");
        refused(&[two, (OLD, "3.7.10", "3.7.10", "9")], &[], "überschrieben");
        let older = ("libnvidia-ngx-dlss.so.3.1", "", "", "3.1");
        refused(&[old, older], &[], "nicht neuer");
        // Super Resolution says nothing about Frame Generation.
        let fg = ("libnvidia-ngx-dlssg.so.310.9.16", "", "", "310.9.16");
        refused(&[old, fg], &[], "fehlt");
    }
}
