//! The user's answer that a guessed folder is the complete game.
//! It only leaves out surrounding folders. Everything inside the folder is always searched.
use crate::{
    library::{self, Inventory},
    profile, storage, swap,
};
use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeSet,
    fs,
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
};

#[derive(Serialize, Deserialize)]
struct Answer {
    root: PathBuf,
    /// The folder shown in the question. Same as `root` or above it.
    folder: PathBuf,
    identity: Identity,
    /// Findings around the folder that the user saw. A new one makes the answer void.
    outside: BTreeSet<PathBuf>,
}
// No device number, it can differ after a restart.
#[derive(Serialize, Deserialize, PartialEq)]
struct Identity {
    inode: u64,
    folders: BTreeSet<String>,
}
fn identity(folder: &Path) -> Result<Identity> {
    let mut folders = BTreeSet::new();
    for e in fs::read_dir(folder)? {
        let e = e?;
        if e.file_type()?.is_dir() {
            folders.insert(e.file_name().to_string_lossy().into_owned());
        }
    }
    Ok(Identity {
        inode: folder.metadata()?.ino(),
        folders,
    })
}
fn outside(inv: &Inventory, folder: &Path) -> Option<BTreeSet<PathBuf>> {
    // Findings beyond the limit are not listed, so they could not be compared.
    if inv.blocked_by.len().max(inv.incomplete_by.len()) >= library::SHOWN {
        return None;
    }
    Some(
        inv.blocked_by
            .iter()
            .chain(&inv.incomplete_by)
            .filter(|f| !f.path.starts_with(folder))
            .map(|f| f.path.clone())
            .collect(),
    )
}
fn file(data: &Path, root: &Path) -> PathBuf {
    data.join("folders")
        .join(format!("{}.json", profile::id(root)))
}
pub fn exists(data: &Path, root: &Path) -> bool {
    file(data, root).is_file()
}
/// Stores a yes for `inv.game_root` with the findings that were on screen.
pub fn accept(data: &Path, root: &Path, inv: &Inventory) -> Result<()> {
    let seen = outside(inv, &inv.game_root);
    ensure!(
        root.starts_with(&inv.game_root) && seen.is_some(),
        "Der Spielordner lässt sich hier nicht bestätigen. Zu viele Fundstellen oder ein unklarer Pfad."
    );
    storage::save(
        &file(data, root),
        &Answer {
            root: root.into(),
            folder: inv.game_root.clone(),
            identity: identity(&inv.game_root)?,
            outside: seen.unwrap_or_default(),
        },
    )
}
pub fn revoke(data: &Path, root: &Path) -> Result<()> {
    Ok(fs::remove_file(file(data, root))?)
}
/// The search that decides about swaps and starts.
pub fn inventory(data: &Path, root: &Path) -> Inventory {
    let mut inv = search(data, root);
    inv.moved = swap::moved(data, root);
    inv
}
fn search(data: &Path, root: &Path) -> Inventory {
    let inv = library::inventory(root);
    if !inv.root_uncertain {
        return inv;
    }
    let Ok(a) = storage::load::<Answer>(&file(data, root)) else {
        return inv;
    };
    let valid = a.root == root
        && a.folder == inv.game_root
        && identity(&a.folder).is_ok_and(|now| now == a.identity)
        && outside(&inv, &a.folder).is_some_and(|now| now.is_subset(&a.outside));
    if !valid {
        return inv;
    }
    // The confirmed folder may lie above `root`. Search all of it, but swap only below `root`.
    let mut own = library::inventory_confirmed(&a.folder);
    own.dlls.retain(|p| p.starts_with(root));
    own
}
/// Joins findings for a message without flooding it.
pub fn short(reasons: &[String]) -> String {
    const MAX: usize = 4;
    let mut text = reasons[..reasons.len().min(MAX)].join("\n");
    if reasons.len() > MAX {
        text += &format!("\nund {} weitere Fundstellen", reasons.len() - MAX)
    }
    text
}

#[cfg(test)]
mod tests {
    use super::*;
    struct Setup {
        _tmp: tempfile::TempDir,
        data: PathBuf,
        around: PathBuf,
        root: PathBuf,
    }
    /// `Ablage/Spiel` next to another game. The temporary folder itself is a boundary.
    fn setup(root: &str) -> Setup {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let around = base.join("Ablage");
        let root = around.join(root);
        fs::create_dir_all(root.join("Daten")).unwrap();
        fs::create_dir_all(around.join("Anderes/EasyAntiCheat")).unwrap();
        Setup {
            data: base.join("data"),
            _tmp: tmp,
            around,
            root,
        }
    }
    impl Setup {
        fn protected(&self) -> bool {
            !inventory(&self.data, &self.root).protected.is_empty()
        }
        fn accept(&self) {
            let inv = library::inventory(&self.root);
            assert!(inv.root_uncertain);
            accept(&self.data, &self.root, &inv).unwrap();
        }
    }
    #[test]
    fn answer_leaves_out_only_the_surroundings() {
        let t = setup("Spiel");
        assert!(t.protected());
        t.accept();
        assert!(!t.protected());
        assert!(!inventory(&t.data, &t.root).root_uncertain);
        // Below an existing folder, so the answer itself stays valid.
        fs::create_dir(t.root.join("Daten/BattlEye")).unwrap();
        assert_eq!(inventory(&t.data, &t.root).protected, ["BattlEye"]);
        fs::remove_dir(t.root.join("Daten/BattlEye")).unwrap();
        assert!(!t.protected());
        revoke(&t.data, &t.root).unwrap();
        assert!(t.protected());
    }
    #[test]
    fn changes_make_the_answer_void() {
        let t = setup("Spiel");
        t.accept();
        fs::create_dir(t.root.join("Neu")).unwrap();
        assert!(t.protected());
        t.accept();
        assert!(!t.protected());
        // A new finding in the surroundings that the user has not seen.
        fs::create_dir(t.around.join("BattlEye")).unwrap();
        assert!(t.protected());
        fs::remove_dir(t.around.join("BattlEye")).unwrap();
        assert!(!t.protected());
        // Another folder with the same content under the same name.
        fs::rename(&t.root, t.around.join("Alt")).unwrap();
        for d in ["Daten", "Neu"] {
            fs::create_dir_all(t.root.join(d)).unwrap();
        }
        assert!(t.protected());
    }
    #[test]
    fn marker_between_program_and_confirmed_folder_still_blocks() {
        let t = setup("Spiel/bin");
        let game = t.around.join("Spiel");
        assert_eq!(library::inventory(&t.root).game_root, game);
        t.accept();
        assert!(!t.protected());
        fs::write(game.join("start_protected_game.exe"), "").unwrap();
        let inv = inventory(&t.data, &t.root);
        assert!(!inv.protected.is_empty(), "{inv:?}");
        assert!(!inv.root_uncertain);
    }
    #[test]
    fn long_lists_are_shortened() {
        let list: Vec<_> = (0..6).map(|n| n.to_string()).collect();
        assert_eq!(short(&list), "0\n1\n2\n3\nund 2 weitere Fundstellen");
        assert_eq!(short(&list[..1]), "0");
    }
}
