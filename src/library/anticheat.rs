//! Embedded marker names and the list of Steam games known to use an anti-cheat.
use serde::Deserialize;
use std::{
    collections::{BTreeMap, HashMap},
    sync::LazyLock,
};

#[derive(Clone, Copy, Debug, Deserialize, PartialEq)]
#[serde(rename_all = "lowercase")]
pub enum Level {
    Block,
    Note,
}
#[derive(Debug, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Rule {
    pub vendor: String,
    pub level: Level,
    files: Vec<String>,
    folders: Vec<String>,
    apps: Vec<String>,
    pub text: String,
    pub sources: Vec<String>,
    /// Names with a weak public source or none, kept because a miss is worse than a false alarm.
    unconfirmed: Vec<String>,
}
impl Default for Rule {
    fn default() -> Self {
        Self {
            vendor: String::new(),
            level: Level::Block,
            files: vec![],
            folders: vec![],
            apps: vec![],
            text: String::new(),
            sources: vec![],
            unconfirmed: vec![],
        }
    }
}
#[derive(Deserialize)]
struct RuleFile {
    rules: Vec<Rule>,
}
#[derive(Deserialize)]
struct AppFile {
    apps: BTreeMap<u32, Vec<String>>,
}

struct Table {
    files: HashMap<&'static str, &'static Rule>,
    folders: HashMap<&'static str, &'static Rule>,
    starts: Vec<(&'static str, &'static Rule)>,
    ends: Vec<(&'static str, &'static Rule)>,
}
static RULES: LazyLock<Vec<Rule>> = LazyLock::new(|| {
    serde_json::from_str::<RuleFile>(include_str!("data/anticheat-rules.json"))
        .expect("embedded anti-cheat rules")
        .rules
});
static APPS: LazyLock<BTreeMap<u32, Vec<String>>> = LazyLock::new(|| {
    serde_json::from_str::<AppFile>(include_str!("data/anticheat-steam-apps.json"))
        .expect("embedded anti-cheat app list")
        .apps
});
static TABLE: LazyLock<Table> = LazyLock::new(|| {
    let mut t = Table {
        files: HashMap::new(),
        folders: HashMap::new(),
        starts: vec![],
        ends: vec![],
    };
    for rule in RULES.iter() {
        for name in &rule.folders {
            t.folders.insert(name, rule);
        }
        for name in &rule.files {
            if let Some(rest) = name.strip_suffix('*') {
                t.starts.push((rest, rule))
            } else if let Some(rest) = name.strip_prefix('*') {
                t.ends.push((rest, rule))
            } else {
                t.files.insert(name, rule);
            }
        }
    }
    t
});

/// `name` has to be lower case.
pub fn folder(name: &str) -> Option<&'static Rule> {
    TABLE.folders.get(name).copied()
}
/// `name` has to be lower case.
pub fn file(name: &str) -> Option<&'static Rule> {
    let t = &*TABLE;
    t.files.get(name).copied().or_else(|| {
        t.starts
            .iter()
            .find(|(s, _)| name.starts_with(s))
            .or_else(|| t.ends.iter().find(|(s, _)| name.ends_with(s)))
            .map(|(_, rule)| *rule)
    })
}
/// Anti-cheat systems of a Steam game with the note rule that applies, if any.
pub fn app(id: u32) -> impl Iterator<Item = (&'static str, Option<&'static Rule>)> {
    APPS.get(&id).into_iter().flatten().map(|name| {
        let rule = RULES
            .iter()
            .find(|r| r.level == Level::Note && r.apps.contains(name));
        (name.as_str(), rule)
    })
}

/// What a player can still do in a protected game.
pub const ADVICE: &str = "Was hier trotzdem geht: DLSS, Ray Reconstruction und Frame Generation im Grafikmenü des Spiels einstellen. Dabei ändert sich keine Spieldatei. Neuere DLSS-Dateien bringt bei solchen Spielen nur ein Update des Spiels. Nicht das Anti-Cheat entfernen, um die Sperre zu umgehen.";

#[cfg(test)]
pub fn all() -> &'static [Rule] {
    &RULES
}
#[cfg(test)]
impl Rule {
    pub fn samples(&self) -> (Vec<String>, &[String]) {
        let files = self.files.iter().map(|f| f.replace('*', "probe")).collect();
        (files, &self.folders)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_rule_is_usable_and_has_a_source() {
        let mut seen = std::collections::BTreeSet::new();
        for r in all() {
            assert!(!r.vendor.is_empty());
            assert!(
                !r.sources.is_empty() && r.sources.iter().all(|s| s.starts_with("https://")),
                "{}",
                r.vendor
            );
            assert_eq!(r.level == Level::Note, !r.text.is_empty(), "{}", r.vendor);
            assert!(!(r.files.is_empty() && r.folders.is_empty() && r.apps.is_empty()));
            for name in r.files.iter().chain(&r.folders) {
                assert_eq!(*name, name.to_lowercase());
                let fixed = name.trim_matches('*');
                assert!(fixed.len() >= 4 && !fixed.contains('*'), "{name}");
            }
            assert!(r.unconfirmed.iter().all(|n| r.files.contains(n)));
            for f in &r.files {
                assert!(seen.insert(f), "{f} doppelt")
            }
        }
    }
    #[test]
    fn similar_names_do_not_match() {
        for name in [
            "vanguard_music.pak",
            "vanguard.exe",
            "vgc.exe.bak",
            "myvgc.exe",
            "battleyes.pak",
            "gameguardian.txt",
            "gameguard.des.txt",
            "easy.dll",
            "eac.dll",
            "faceitem.dll",
            "ace.dll",
            "ace-base.pak",
            "be.exe",
            "cube.exe",
            "maybe.exe",
            "item",
            "xem",
            "randgrid.pak",
            "punkbuster.txt",
            "equ8",
            "denuvo.dll",
        ] {
            assert!(file(name).is_none(), "{name}")
        }
        for name in ["vanguard", "pb", "ace", "faceit", "anticheat", "be"] {
            assert!(folder(name).is_none(), "{name}")
        }
    }
    #[test]
    fn steam_list_separates_notes_from_blocks() {
        assert!(app(553850).any(|(n, r)| n == "nProtect GameGuard" && r.is_none()));
        assert!(app(570).all(|(_, r)| r.is_some()));
        assert_eq!(app(1).count(), 0);
        assert!(APPS.len() > 600);
        let text = include_str!("data/anticheat-steam-apps.json");
        assert!(text.contains("MIT License") && text.contains("Starz0r"));
    }
}
