//! Whether the profile launcher is entered in Steam's launch options. Read-only.
use crate::{
    book::{self, Book},
    library::{self, Steam, vdf},
    profile,
};
use std::path::{Path, PathBuf};

#[derive(Clone, Debug, PartialEq)]
pub enum Entry {
    Set,
    /// With the options that are entered instead.
    Missing(String),
    /// It is the launcher of another game folder.
    Other,
    /// The program is no longer there.
    Gone(PathBuf),
    /// Without `%command%` behind it the launcher has nothing to start.
    NoCommand,
    Unknown(String),
}

/// Splits a command line like a shell, without expanding anything.
pub fn words(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut word: Option<String> = None;
    let mut quote = None;
    let mut chars = line.chars();
    while let Some(c) = chars.next() {
        match (quote, c) {
            (None, c) if c.is_whitespace() => out.extend(word.take()),
            (None, '\'' | '"') => {
                quote = Some(c);
                word.get_or_insert_default();
            }
            (Some(q), c) if c == q => quote = None,
            (None | Some('"'), '\\') => word.get_or_insert_default().extend(chars.next()),
            (_, c) => word.get_or_insert_default().push(c),
        }
    }
    out.extend(word);
    out
}
/// Position of `--run` and the profile key in launch options such as `'/…/dlss-manager' --run KEY %command%`.
pub fn parts(words: &[String]) -> Option<(usize, String)> {
    words.iter().enumerate().find_map(|(at, word)| {
        let key = words.get(at + 1).filter(|_| word == "--run" && at > 0)?;
        (key.len() == 64 && key.bytes().all(|b| b.is_ascii_hexdigit()))
            .then(|| (at, key.to_ascii_lowercase()))
    })
}
/// Launch options per app from `localconfig.vdf`, `None` if the file is damaged.
pub fn launch_options(text: &str) -> Option<Vec<(String, String)>> {
    let mut out = Vec::new();
    vdf::walk(text, |path, key, value| {
        if key.eq_ignore_ascii_case("LaunchOptions")
            && let [.., apps, id] = path
            && apps.eq_ignore_ascii_case("apps")
        {
            out.push((id.clone(), value))
        }
    })?;
    Some(out)
}
/// The account that used this Steam last.
fn last_user(steam: &Path) -> Option<String> {
    // The number that every 64-bit id of a person starts from.
    const BASE: u64 = 76_561_197_960_265_728;
    let text = library::read_text(&steam.join("config/loginusers.vdf"), 4 << 20)?;
    let mut found = Vec::new();
    vdf::walk(&text, |path, key, value| {
        if key.eq_ignore_ascii_case("MostRecent")
            && value == "1"
            && let [_, id] = path
        {
            found.extend(id.parse::<u64>().ok().and_then(|n| n.checked_sub(BASE)))
        }
    })?;
    let [id] = found[..] else { return None };
    Some(id.to_string())
}
fn judge(data: &Path, root: &Path, options: &str) -> Entry {
    let words = words(options);
    let Some((at, key)) = parts(&words) else {
        return Entry::Missing(options.trim().into());
    };
    let own = profile::id(root);
    // The launcher follows a saved reference from an old folder to the present one.
    let followed = || {
        let old = Book::read(&data.join("profiles").join(format!("{key}.json"))).ok()?;
        (book::file(data, &old.root).file_stem()? == key.as_str()).then_some(())?;
        Some(old.follow(data).ok()?.root == root)
    };
    if key != own && followed() != Some(true) {
        return Entry::Other;
    }
    let program = PathBuf::from(&words[at - 1]);
    if program.is_absolute() && !program.is_file() {
        return Entry::Gone(program);
    }
    if !words[at + 2..].iter().any(|w| w.contains("%command%")) {
        return Entry::NoCommand;
    }
    Entry::Set
}
pub fn check(data: &Path, root: &Path, steam: &Steam) -> Entry {
    let mut users: Vec<_> = library::entries(&steam.dir.join("userdata"))
        .filter(|p| {
            let name = p.file_name().and_then(|n| n.to_str());
            name.is_some_and(|n| n != "0" && n.parse::<u32>().is_ok())
        })
        .collect();
    if users.len() > 1
        && let Some(id) = last_user(&steam.dir)
        && users.iter().any(|p| p.ends_with(&id))
    {
        users.retain(|p| p.ends_with(&id))
    }
    let one = |user: &PathBuf| {
        let app = steam.app;
        let options = if steam.added {
            library::read_bytes(&user.join("config/shortcuts.vdf"), 16 << 20).and_then(|b| {
                let mut all = vdf::shortcuts(&b).into_iter();
                all.find(|s| s.id == app).map(|s| s.options)
            })
        } else {
            library::read_bytes(&user.join("config/localconfig.vdf"), 64 << 20).and_then(|b| {
                let all = launch_options(&String::from_utf8_lossy(&b))?;
                let own = all.into_iter().find(|(id, _)| *id == app.to_string());
                Some(own.map(|(_, o)| o).unwrap_or_default())
            })
        };
        match options {
            Some(o) => judge(data, root, &o),
            None => Entry::Unknown("Die Datei mit den Startoptionen ist nicht lesbar.".into()),
        }
    };
    let mut found = users.iter().map(one);
    let Some(first) = found.next() else {
        return Entry::Unknown("In diesem Steam ist kein Benutzerkonto zu finden.".into());
    };
    if found.any(|e| e != first) {
        return Entry::Unknown(
            "Hier gibt es mehrere Steam-Konten mit verschiedenen Startoptionen.".into(),
        );
    }
    first
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::profile::Profile;
    use std::fs;

    #[test]
    fn splits_like_a_shell() {
        assert_eq!(
            words(r#"A="b c" '/x y/it'"'"'s' a\ b "q\"" ''  %command%"#),
            ["A=b c", "/x y/it's", "a b", "q\"", "", "%command%"]
        );
        for open in ["'", "\"a", "\\", ""] {
            words(open);
        }
    }
    #[test]
    fn finds_the_launcher_of_this_game_and_account() {
        let t = tempfile::tempdir().unwrap();
        let base = t.path().canonicalize().unwrap();
        let (data, root) = (base.join("data"), base.join("Spiel"));
        fs::create_dir_all(root.join("bin")).unwrap();
        let app = base.join("dlss manager");
        fs::write(&app, "").unwrap();
        let mut steam = Steam {
            dir: base.join("Steam"),
            app: 42,
            ..Default::default()
        };
        let write = |path: PathBuf, text: &[u8]| {
            fs::create_dir_all(path.parent().unwrap()).unwrap();
            fs::write(path, text).unwrap()
        };
        let set = |user: &str, options: &str| {
            let options = options.replace('\\', "\\\\").replace('"', "\\\"");
            let text = format!(
                r#""U" {{ "Software" {{ "Valve" {{ "Steam" {{ "apps" {{ "42" {{ "LaunchOptions" "{options}" }} }} }} }} }} }}"#
            );
            let user = base.join("Steam/userdata").join(user);
            write(user.join("config/localconfig.vdf"), text.as_bytes())
        };
        let check = |steam: &Steam| check(&data, &root, steam);
        assert!(matches!(check(&steam), Entry::Unknown(_)));
        let line = |app: &Path, root: &Path| {
            format!("'{}' --run {} %command%", app.display(), profile::id(root))
        };
        let good = line(&app, &root);
        set("0", "");
        set("7", "");
        assert_eq!(check(&steam), Entry::Missing("".into()));
        set("7", "mangohud %command%");
        assert_eq!(check(&steam), Entry::Missing("mangohud %command%".into()));
        set("7", &format!("A=\"b c\" {good} -dx12"));
        assert_eq!(check(&steam), Entry::Set);
        set("7", good.trim_end_matches("%command%"));
        assert_eq!(check(&steam), Entry::NoCommand);
        set("7", &line(&base.join("weg"), &root));
        assert_eq!(check(&steam), Entry::Gone(base.join("weg")));

        // Profiles of a subfolder count once they were taken over.
        let old = root.join("bin");
        set("7", &line(&app, &old));
        assert_eq!(check(&steam), Entry::Other);
        Book::save(&data, &old, "Demo", &Profile::default(), None).unwrap();
        assert_eq!(check(&steam), Entry::Other);
        Book::take_over(&data, &root, &old).unwrap();
        assert_eq!(check(&steam), Entry::Set);

        // Two accounts, the last one counts if Steam names it.
        set("8", "");
        assert!(matches!(check(&steam), Entry::Unknown(_)));
        let login = |recent: u64| {
            let text = format!(
                r#""users" {{ "76561197960265735" {{ "MostRecent" "{}" }} "76561197960265736" {{ "mostrecent" "{}" }} }}"#,
                u8::from(recent == 7),
                u8::from(recent == 8)
            );
            write(base.join("Steam/config/loginusers.vdf"), text.as_bytes())
        };
        login(7);
        assert_eq!(check(&steam), Entry::Set);
        login(8);
        assert_eq!(check(&steam), Entry::Missing("".into()));
        write(
            base.join("Steam/userdata/8/config/localconfig.vdf"),
            b"\"U\" {",
        );
        assert!(matches!(check(&steam), Entry::Unknown(_)));

        // A game that was added by hand.
        let mut bytes = b"\0shortcuts\0\x000\0\x02appid\0\x2a\0\0\0\x01LaunchOptions\0".to_vec();
        bytes.extend(good.bytes());
        bytes.extend(b"\0\x08\x08\x08");
        write(base.join("Steam/userdata/8/config/shortcuts.vdf"), &bytes);
        steam.added = true;
        assert_eq!(check(&steam), Entry::Set);
        steam.app = 43;
        assert!(matches!(check(&steam), Entry::Unknown(_)));
    }
}
