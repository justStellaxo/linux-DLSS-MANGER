//! Games from Heroic, Lutris, Bottles, Faugus and desktop entries.
use super::{
    Game, entries, folder_name, read_text, root,
    runner::{self, Runner},
};
use serde_json::Value;
use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

const MAX: u64 = 64 << 20;

fn files(root: &Path, depth: u8, visit: &mut impl FnMut(&Path)) {
    for p in entries(root) {
        let Ok(m) = p.symlink_metadata() else {
            continue;
        };
        if m.is_file() {
            visit(&p)
        } else if depth > 0 && m.is_dir() {
            files(&p, depth - 1, visit)
        }
    }
}
fn json(p: &Path) -> Option<Value> {
    serde_json::from_str(&read_text(p, MAX)?).ok()
}
fn yaml(p: &Path) -> Option<Value> {
    let text = read_text(p, 1 << 20)?;
    // The parser needs minutes for thousands of nested levels. Launchers use fewer than ten.
    let mut open = 0_usize;
    let deep = text.lines().any(|line| {
        open = line.bytes().fold(open, |n, b| match b {
            b'[' | b'{' => n + 1,
            b']' | b'}' => n.saturating_sub(1),
            _ => n,
        });
        open > 200 || line.matches("- ").count() > 200 || line.matches("? ").count() > 200
    });
    (!deep).then(|| serde_yaml_ng::from_str(&text).ok())?
}
fn field<'a>(v: &'a Value, keys: &[&str]) -> &'a str {
    keys.iter()
        .find_map(|k| v[*k].as_str().filter(|s| !s.is_empty()))
        .unwrap_or_default()
}
fn expand(raw: &str, home: &Path) -> PathBuf {
    match raw.strip_prefix("~/") {
        Some(rel) => home.join(rel),
        None => raw.into(),
    }
}
/// Visits all objects, no matter how the launcher nests them.
fn objects<'a>(v: &'a Value, visit: &mut impl FnMut(&'a Value)) {
    if v.is_object() {
        visit(v)
    }
    for child in v
        .as_object()
        .into_iter()
        .flat_map(|o| o.values())
        .chain(v.as_array().into_iter().flatten())
    {
        objects(child, visit)
    }
}

struct Found {
    launcher: &'static str,
    name: String,
    /// Program or folder.
    path: PathBuf,
    /// `path` is the installation folder according to the launcher.
    installed: bool,
    prefix: Option<PathBuf>,
    runner: Runner,
}
fn push(out: &mut Vec<Game>, home: &Path, f: Found) {
    if !f.path.is_absolute() {
        return;
    }
    let Some((root, uncertain)) = root::from_exe(&f.path, home) else {
        return;
    };
    let is_file = f.path.is_file();
    let (root, uncertain) = if f.installed && !is_file {
        (f.path.clone(), false)
    } else {
        (root, uncertain)
    };
    out.push(Game {
        name: if f.name.trim().is_empty() {
            folder_name(&root)
        } else {
            f.name
        },
        root,
        launcher: f.launcher.into(),
        runner: f.runner.label(),
        runner_info: f.runner,
        prefix: f.prefix.filter(|p| p.is_absolute()),
        exe: is_file.then_some(f.path),
        root_uncertain: uncertain,
        ..Default::default()
    })
}
/// Launchers name a build by its folder. It is searched in the usual places.
fn build(name: &str, places: &[PathBuf]) -> Runner {
    let safe = !name.is_empty() && !name.contains('/') && name != "." && name != "..";
    let path = places
        .iter()
        .filter(|_| safe)
        .map(|p| p.join(name))
        .find(|p| p.is_dir());
    runner::describe(name, path, false)
}
fn proton_places(home: &Path) -> Vec<PathBuf> {
    [
        ".local/share/Steam/compatibilitytools.d",
        ".steam/steam/compatibilitytools.d",
        ".var/app/com.valvesoftware.Steam/.local/share/Steam/compatibilitytools.d",
    ]
    .iter()
    .map(|p| home.join(p))
    .chain(["/usr/share/steam/compatibilitytools.d".into()])
    .collect()
}

fn heroic_runner(settings: &Value) -> Option<Runner> {
    let wine = &settings["wineVersion"];
    let bin = Path::new(field(wine, &["bin"]));
    let name = field(wine, &["name"]);
    if name.is_empty() && bin.as_os_str().is_empty() {
        return None;
    }
    let proton = wine["type"] == "proton";
    // ".../GE-Proton11-20/proton" or ".../wine-ge-8-26/bin/wine"
    let dir = if proton {
        bin.parent()
    } else {
        bin.parent()
            .filter(|p| p.ends_with("bin"))
            .and_then(Path::parent)
            .filter(|p| *p != Path::new("/usr"))
    };
    let mut found = runner::describe(name, dir.map(PathBuf::from), proton);
    if !proton {
        found.kind = runner::RunnerKind::Wine
    }
    Some(found)
}
fn heroic(base: &Path, home: &Path, out: &mut Vec<Game>) {
    let mut titles = HashMap::new();
    let mut found = Vec::new();
    files(base, 3, &mut |file| {
        let name = folder_name(file);
        if !name.ends_with(".json") {
            return;
        }
        let installed = name.starts_with("installed") || name == "library.json";
        if !installed && !name.ends_with("_library.json") {
            return;
        }
        let Some(v) = json(file) else { return };
        objects(&v, &mut |o| {
            let id = field(o, &["app_name", "appName", "id"]);
            let title = field(o, &["title"]);
            if !id.is_empty() && !title.is_empty() {
                titles.entry(id.to_owned()).or_insert(title.to_owned());
            }
        });
        if installed {
            found.push(v)
        }
    });
    let defaults = json(&base.join("config.json"))
        .map(|v| v["defaultSettings"].clone())
        .unwrap_or_default();
    for v in &found {
        objects(v, &mut |o| {
            let install = if o["install"].is_object() {
                &o["install"]
            } else {
                o
            };
            let id = field(o, &["app_name", "appName", "id"]);
            let folder = field(install, &["install_path", "installPath", "path"]);
            let sideload = o["runner"] == "sideload";
            let program = field(install, &["executable"]);
            let raw = if sideload && !program.is_empty() {
                program
            } else if folder.is_empty() {
                field(o, &["folder_name"])
            } else {
                folder
            };
            // The nested "install" object is visited again on its own, but without a name.
            if raw.is_empty()
                || id.is_empty() && field(o, &["title"]).is_empty()
                || id == "gog-redist"
                || install["is_dlc"] == true
            {
                return;
            }
            let own = if id.is_empty() || id.contains('/') {
                Value::Null
            } else {
                json(&base.join(format!("GamesConfig/{id}.json")))
                    .map(|v| v[id].clone())
                    .unwrap_or_default()
            };
            let linux = field(install, &["platform"]).eq_ignore_ascii_case("linux");
            let runner = if linux {
                Runner::native()
            } else {
                heroic_runner(&own)
                    .or_else(|| heroic_runner(&defaults))
                    .unwrap_or_default()
            };
            let prefix = field(&own, &["winePrefix"]);
            let name = match field(o, &["title"]) {
                "" => titles.get(id).cloned().unwrap_or_default(),
                title => title.into(),
            };
            push(
                out,
                home,
                Found {
                    launcher: "Heroic",
                    name,
                    path: expand(raw, home),
                    installed: !sideload,
                    prefix: (!linux && !prefix.is_empty()).then(|| expand(prefix, home)),
                    runner,
                },
            )
        })
    }
}

/// Lutris keeps names of games added by hand in its database. The file name has the same words.
fn from_slug(stem: &str) -> String {
    let slug = stem
        .rsplit_once('-')
        .filter(|(_, n)| n.len() >= 9 && n.bytes().all(|b| b.is_ascii_digit()))
        .map_or(stem, |(s, _)| s);
    slug.split(['-', '_'])
        .filter(|w| !w.is_empty())
        .map(|w| {
            let mut c = w.chars();
            c.next()
                .map(|f| f.to_uppercase().collect::<String>() + c.as_str())
                .unwrap_or_default()
        })
        .collect::<Vec<_>>()
        .join(" ")
}
fn lutris(config: &Path, data: &Path, home: &Path, out: &mut Vec<Game>) {
    let mut places = vec![data.join("runners/wine"), data.join("runners/proton")];
    places.extend(proton_places(home));
    let default = [config, data]
        .iter()
        .find_map(|d| yaml(&d.join("runners/wine.yml")))
        .map(|v| field(&v["wine"], &["version"]).to_owned())
        .unwrap_or_default();
    for base in [config, data] {
        files(&base.join("games"), 1, &mut |file| {
            if file.extension().is_none_or(|e| e != "yml" && e != "yaml") {
                return;
            }
            let Some(v) = yaml(file) else { return };
            let game = &v["game"];
            let raw = field(game, &["exe", "main_file", "path"]);
            if raw.is_empty() {
                return;
            }
            let prefix = Some(field(game, &["prefix"]))
                .filter(|s| !s.is_empty())
                .map(|s| expand(s, home));
            let mut path = expand(raw, home);
            if !path.is_absolute()
                && let Some(p) = &prefix
            {
                path = p.join(path)
            }
            let windows = path.extension().is_some_and(|e| {
                ["exe", "bat", "msi", "lnk"]
                    .iter()
                    .any(|x| e.eq_ignore_ascii_case(x))
            });
            let runner = if windows || v["wine"].is_object() {
                let name = Some(field(&v["wine"], &["version"]))
                    .filter(|s| !s.is_empty())
                    .unwrap_or(&default);
                let mut r = build(name, &places);
                if r.kind == runner::RunnerKind::Unknown && !name.is_empty() {
                    r.kind = runner::RunnerKind::Wine
                }
                r
            } else {
                Runner::native()
            };
            let name = match field(&v, &["name"]) {
                "" => from_slug(&file.file_stem().unwrap_or_default().to_string_lossy()),
                name => name.into(),
            };
            push(
                out,
                home,
                Found {
                    launcher: "Lutris",
                    name,
                    path,
                    installed: false,
                    prefix,
                    runner,
                },
            )
        })
    }
}

fn bottles(base: &Path, home: &Path, out: &mut Vec<Game>) {
    for bottle in entries(&base.join("bottles")) {
        if bottle.is_symlink() || !bottle.is_dir() {
            continue;
        }
        let config = yaml(&bottle.join("bottle.yml")).unwrap_or_default();
        let runner = build(field(&config, &["Runner"]), &[base.join("runners")]);
        let mut programs = vec![config["External_Programs"].clone()];
        files(&bottle.join("programs"), 0, &mut |file| {
            if file.extension().is_some_and(|e| e == "yml" || e == "yaml") {
                programs.extend(yaml(file))
            }
        });
        for v in &programs {
            objects(v, &mut |o| {
                let raw = field(o, &["path", "executable"]);
                if raw.is_empty() || o["removed"] == true {
                    return;
                }
                let path = if raw.get(..3).is_some_and(|s| s.eq_ignore_ascii_case("C:\\")) {
                    bottle.join("drive_c").join(raw[3..].replace('\\', "/"))
                } else {
                    expand(raw, home)
                };
                push(
                    out,
                    home,
                    Found {
                        launcher: "Bottles",
                        name: field(o, &["name"]).into(),
                        path,
                        installed: false,
                        prefix: Some(bottle.clone()),
                        runner: runner.clone(),
                    },
                )
            })
        }
    }
}

fn faugus(base: &Path, home: &Path, out: &mut Vec<Game>) {
    let Some(v) = json(&base.join("games.json")) else {
        return;
    };
    let places = proton_places(home);
    objects(&v, &mut |o| {
        let raw = field(o, &["path"]);
        if raw.is_empty() {
            return;
        }
        let prefix = field(o, &["prefix"]);
        push(
            out,
            home,
            Found {
                launcher: "Faugus",
                name: field(o, &["title", "name"]).into(),
                path: expand(raw, home),
                installed: false,
                prefix: (!prefix.is_empty()).then(|| expand(prefix, home)),
                runner: build(field(o, &["runner"]), &places),
            },
        )
    })
}

/// Only reads the entry. The command is never run.
fn desktop(file: &Path, home: &Path, out: &mut Vec<Game>) {
    if file.extension().is_none_or(|ext| ext != "desktop") {
        return;
    }
    let Some(text) = read_text(file, 1 << 20) else {
        return;
    };
    let main: Vec<_> = text
        .lines()
        .skip_while(|l| l.trim() != "[Desktop Entry]")
        .skip(1)
        .take_while(|l| !l.starts_with('['))
        .collect();
    let val = |key: &str| {
        main.iter()
            .find_map(|l| l.split_once('=').filter(|(k, _)| k.trim() == key))
            .map(|(_, v)| v.trim())
            .unwrap_or_default()
    };
    if !val("Categories").split(';').any(|v| v == "Game") {
        return;
    }
    let exe = val("Exec");
    let program = match exe.strip_prefix('"') {
        Some(q) => q.split('"').next().unwrap_or_default(),
        None => exe.split_whitespace().next().unwrap_or_default(),
    };
    // Launchers and stores list themselves as games.
    let own = Path::new(program)
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .to_lowercase();
    if [
        "steam",
        "heroic",
        "lutris",
        "bottles",
        "faugus",
        "protonup",
        "protonplus",
    ]
    .iter()
    .any(|s| own.starts_with(s))
    {
        return;
    }
    let path = match val("Path") {
        "" => program,
        path => path,
    };
    if ["/usr/", "/bin/", "/opt/"]
        .iter()
        .any(|p| path.starts_with(p))
    {
        return;
    }
    push(
        out,
        home,
        Found {
            launcher: "Desktop",
            name: val("Name").into(),
            path: expand(path, home),
            installed: false,
            prefix: None,
            runner: Runner::default(),
        },
    )
}

pub fn games(home: &Path, out: &mut Vec<Game>) {
    for dir in [
        ".config/faugus-launcher",
        ".var/app/io.github.Faugus.faugus-launcher/config/faugus-launcher",
    ] {
        faugus(&home.join(dir), home, out)
    }
    for dir in [
        ".config/heroic",
        ".config/legendary",
        ".var/app/com.heroicgameslauncher.hgl/config/heroic",
    ] {
        heroic(&home.join(dir), home, out)
    }
    for (config, data) in [
        (".config/lutris", ".local/share/lutris"),
        (
            ".var/app/net.lutris.Lutris/config/lutris",
            ".var/app/net.lutris.Lutris/data/lutris",
        ),
    ] {
        lutris(&home.join(config), &home.join(data), home, out)
    }
    for dir in [
        ".local/share/bottles",
        ".var/app/com.usebottles.bottles/data/bottles",
    ] {
        bottles(&home.join(dir), home, out)
    }
    files(&home.join(".local/share/applications"), 2, &mut |file| {
        desktop(file, home, out)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::library::runner::RunnerKind;
    use std::fs;
    struct Home(tempfile::TempDir);
    impl Home {
        fn new(files: &[(&str, &str)]) -> Self {
            let h = Self(tempfile::tempdir().unwrap());
            for (p, text) in files {
                h.file(p, text.as_bytes())
            }
            h
        }
        fn path(&self) -> PathBuf {
            self.0.path().canonicalize().unwrap()
        }
        fn file(&self, rel: &str, data: &[u8]) {
            let p = self.path().join(rel);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            fs::write(p, data).unwrap()
        }
        fn games(&self) -> Vec<Game> {
            let mut out = Vec::new();
            games(&self.path(), &mut out);
            out.sort_by_key(|g| g.name.clone());
            out
        }
    }
    const EXE: (&str, &str) = ("Games/Titel/bin/x64/play.exe", "");

    #[test]
    fn all_launchers_find_the_real_root() {
        let h = Home::new(&[
            EXE,
            (
                ".config/faugus-launcher/games.json",
                r#"[{"gameid":"f","title":"F","path":"~/Games/Titel/bin/x64/play.exe","prefix":"~/Faugus/f","runner":"Proton-CachyOS Latest"}]"#,
            ),
            (
                ".config/heroic/sideload_apps/library.json",
                r#"{"games":[{"runner":"sideload","app_name":"abc","title":"H","install":{"executable":"~/Games/Titel/bin/x64/play.exe","platform":"Windows","is_dlc":false}}]}"#,
            ),
            (
                ".config/lutris/games/mein-titel-1712345678.yml",
                "game:\n  exe: ~/Games/Titel/bin/x64/play.exe\n  prefix: ~/Games/pfx\nwine:\n  version: wine-ge-8-26-x86_64\n",
            ),
            (
                ".local/share/bottles/bottles/test/bottle.yml",
                "Name: Test\nPath: test\nRunner: soda-9.0-1\nExternal_Programs:\n  x:\n    executable: play.exe\n    name: B\n    path: ~/Games/Titel/bin/x64/play.exe\n    folder: ~/Games\n",
            ),
            (
                ".local/share/applications/demo.desktop",
                "[Desktop Entry]\nCategories=Game;\nName=D\nExec=\"/bin/false\"\nPath=~/Games/Titel/bin\n[Desktop Action x]\nName=falsch\n",
            ),
        ]);
        let all = h.games();
        let names: Vec<_> = all.iter().map(|g| g.name.as_str()).collect();
        assert_eq!(names, ["B", "D", "F", "H", "Mein Titel"]);
        for g in &all {
            assert_eq!(g.root, h.path().join("Games/Titel"), "{}", g.launcher);
            assert!(!g.root_uncertain);
        }
        use RunnerKind::*;
        let kinds: Vec<_> = all.iter().map(|g| g.runner_info.kind).collect();
        assert_eq!(kinds, [Wine, Unknown, CachyProton, Unknown, Wine]);
        assert_eq!(all[4].runner, "wine-ge-8-26-x86_64");
        assert_eq!(all[4].prefix, Some(h.path().join("Games/pfx")));
    }
    #[test]
    fn heroic_titles_runner_and_leftovers() {
        let h = Home::new(&[
            ("wo/anders/Spiel/x.exe", ""),
            ("Games/Heroic/Linux/x.sh", ""),
            (".config/heroic/tools/redist/gog/x", ""),
            ("Games/Heroic/Dlc/x", ""),
            (
                ".config/heroic/gog_store/installed.json",
                r#"{"installed":[
                {"appName":"11","install_path":"~/wo/anders/Spiel","platform":"windows","is_dlc":false},
                {"appName":"12","install_path":"~/Games/Heroic/Linux","platform":"linux"},
                {"appName":"13","install_path":"~/Games/Heroic/Dlc","platform":"linux","is_dlc":true},
                {"appName":"gog-redist","install_path":"~/.config/heroic/tools/redist/gog"}]}"#,
            ),
            (
                ".config/heroic/store_cache/gog_library.json",
                r#"{"games":[{"app_name":"11","title":"Elf","install":{}},{"app_name":"12","title":"Zwölf"}]}"#,
            ),
            (".config/heroic/tools/proton/GE-Proton11-20/proton", ""),
            (
                ".config/heroic/tools/proton/GE-Proton11-20/version",
                "1765000000 GE-Proton11-20",
            ),
        ]);
        let bin = h
            .path()
            .join(".config/heroic/tools/proton/GE-Proton11-20/proton");
        let config = serde_json::json!({"11":{"winePrefix":"/p/elf","wineVersion":{"bin":bin,"name":"Proton - GE-Proton11-20","type":"proton"}},"version":"v0"});
        h.file(
            ".config/heroic/GamesConfig/11.json",
            config.to_string().as_bytes(),
        );
        let all = h.games();
        assert_eq!(all.len(), 2, "{all:?}");
        let g = &all[0];
        assert_eq!((g.name.as_str(), g.root_uncertain), ("Elf", false));
        assert_eq!(g.root, h.path().join("wo/anders/Spiel"));
        assert_eq!(g.runner_info.kind, RunnerKind::GeProton);
        assert_eq!(g.runner_info.version, "GE-Proton11-20");
        assert_eq!(g.runner_info.path.as_deref(), bin.parent());
        assert_eq!(g.prefix, Some("/p/elf".into()));
        assert_eq!(all[1].name, "Zwölf");
        assert_eq!(all[1].runner_info.kind, RunnerKind::Native);
    }
    #[test]
    fn heroic_default_runner() {
        let h = Home::new(&[
            ("Games/E/x.exe", ""),
            (
                ".config/heroic/legendaryConfig/legendary/installed.json",
                r#"{"Epic":{"app_name":"Epic","install_path":"~/Games/E","title":"E","is_dlc":false}}"#,
            ),
            (
                ".config/heroic/config.json",
                r#"{"defaultSettings":{"wineVersion":{"bin":"/usr/bin/wine","name":"Wine Default","type":"wine"}}}"#,
            ),
        ]);
        let all = h.games();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].runner_info.kind, RunnerKind::Wine);
        assert_eq!(all[0].runner_info.path, None);
    }
    #[test]
    fn lutris_names_and_native_games() {
        let h = Home::new(&[
            ("Games/N/start.sh", ""),
            ("Games/W/w.exe", ""),
            (
                ".local/share/lutris/games/n-1712345678.yml",
                "name: 'Native: Titel'\ngame:\n  exe: ~/Games/N/start.sh\n",
            ),
            (
                ".config/lutris/games/w-1.yml",
                "game:\n  exe: w.exe\n  prefix: ~/Games/W\n",
            ),
            (
                ".config/lutris/runners/wine.yml",
                "wine:\n  version: GE-Proton11-20\n",
            ),
            (
                ".config/lutris/games/steam-1712345679.yml",
                "game:\n  appid: '570'\n",
            ),
        ]);
        let all = h.games();
        assert_eq!(all.len(), 2);
        assert_eq!(all[0].name, "Native: Titel");
        assert_eq!(all[0].runner_info.kind, RunnerKind::Native);
        assert_eq!(all[1].name, "W 1");
        assert_eq!(all[1].runner_info.kind, RunnerKind::GeProton);
        assert_eq!(from_slug("the-witcher-3-1712345678"), "The Witcher 3");
    }
    #[test]
    fn bottles_windows_paths() {
        let h = Home::new(&[
            (
                ".local/share/bottles/bottles/b/drive_c/Program Files/T/bin/t.exe",
                "",
            ),
            (
                ".local/share/bottles/bottles/b/programs/alt.yaml",
                "path: 'c:\\Program Files\\T\\bin\\t.exe'\nname: Alt",
            ),
        ]);
        let all = h.games();
        assert_eq!(all.len(), 1);
        assert!(all[0].root.ends_with("drive_c/Program Files/T"));
        assert!(!all[0].root_uncertain);
    }
    #[test]
    fn home_and_library_folders_are_no_games() {
        let h = Home::new(&[
            ("lose.exe", ""),
            ("Games/lose.exe", ""),
            (
                ".config/faugus-launcher/games.json",
                r#"[{"title":"1","path":"~/lose.exe"},{"title":"2","path":"~/Games/lose.exe"},{"title":"3","path":"relativ.exe"},{"title":4,"path":["x"]}]"#,
            ),
            (
                ".local/share/applications/a.desktop",
                "[Desktop Entry]\nCategories=Game;\nName=A\nExec=steam steam://rungameid/1\n",
            ),
        ]);
        assert!(h.games().is_empty());
    }
    #[test]
    fn damaged_files_are_skipped() {
        let good = Home::new(&[
            EXE,
            (
                ".config/lutris/games/ok.yml",
                "game:\n  exe: ~/Games/Titel/bin/x64/play.exe\n",
            ),
        ]);
        let nested = "[".repeat(100_000);
        let steps: String = (0..1400)
            .map(|n| format!("{}a:\n", " ".repeat(n)))
            .collect();
        let bomb: String = (1..30)
            .map(|n| format!("a{n}: &a{n} [*a{0},*a{0},*a{0}]\n", n - 1))
            .collect();
        let bomb = format!("a0: &a0 x\n{bomb}");
        for data in [
            &b"{\"games\":[{\"path\":"[..],
            b"\xff\xfe\0\0",
            b"",
            b"null",
            b"[1,[2,\"x\"],{\"install\":3}]",
            nested.as_bytes(),
            "- ".repeat(100_000).as_bytes(),
            "? ".repeat(100_000).as_bytes(),
            steps.as_bytes(),
            bomb.as_bytes(),
        ] {
            for file in [
                ".config/faugus-launcher/games.json",
                ".config/heroic/gog_store/installed.json",
                ".config/heroic/config.json",
                ".config/heroic/sideload_apps/library.json",
                ".config/lutris/games/x.yml",
                ".config/lutris/runners/wine.yml",
                ".local/share/bottles/bottles/b/bottle.yml",
                ".local/share/bottles/bottles/b/programs/p.yaml",
                ".local/share/applications/x.desktop",
            ] {
                good.file(file, data)
            }
            assert_eq!(good.games().len(), 1);
        }
        for dir in [".config/heroic", ".local/share/applications"] {
            std::process::Command::new("mkfifo")
                .arg(good.path().join(dir).join("library.json"))
                .status()
                .unwrap();
        }
        assert_eq!(good.games().len(), 1);
    }
}
