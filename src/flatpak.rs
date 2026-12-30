//! Steam as a Flatpak: what programs in its sandbox see, and what they have to be allowed.
//! Everything here only reads. Sources are flatpak-override(1), flatpak-metadata(5), flatpak-run(1)
//! and the manifest of com.valvesoftware.Steam.
use crate::library;
use std::{
    ffi::OsString,
    path::{Component, Path, PathBuf},
    sync::OnceLock,
};

pub const ID: &str = "com.valvesoftware.Steam";

/// The manifest has `--persist=.`, so this folder takes the place of the home folder inside.
pub fn private(home: &Path) -> PathBuf {
    home.join(".var/app").join(ID)
}
/// Some systems keep `/home` in `/var` and use both names.
fn homes(home: &Path) -> Vec<PathBuf> {
    let mut all = vec![home.to_owned()];
    all.extend(
        home.strip_prefix("/var")
            .ok()
            .map(|p| Path::new("/").join(p)),
    );
    all
}
/// Where a path that Steam or a game wrote down lies outside of the sandbox.
pub fn outside(home: &Path, path: &Path) -> PathBuf {
    let rel = homes(home)
        .iter()
        .find_map(|h| path.strip_prefix(h).ok().map(Path::to_owned));
    let Some(rel) = rel.filter(|r| !r.starts_with(".var/app")) else {
        return path.into();
    };
    let own = private(home).join(rel);
    // Folders that were shared leave an empty one with the same name behind.
    if own.is_file() || library::entries(&own).next().is_some() {
        own
    } else {
        path.into()
    }
}
/// Other names for a folder of this Steam, as its own processes show them.
pub fn aliases(home: &Path, game: &Path) -> Vec<PathBuf> {
    match game.strip_prefix(private(home)) {
        Ok(rel) => homes(home).iter().map(|h| h.join(rel)).collect(),
        Err(_) => vec![],
    }
}
/// The data folder of the user when called from inside, where `XDG_DATA_HOME` is a private one.
pub fn shared(get: impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    get("FLATPAK_ID")?;
    let path = |key| get(key).map(PathBuf::from).filter(|p| p.is_absolute());
    path("HOST_XDG_DATA_HOME").or_else(|| path("HOME").map(|h| h.join(".local/share")))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Access {
    None,
    Read,
    Write,
}
/// Folders of this system that the names in the permissions stand for.
pub struct Host {
    pub home: PathBuf,
    pub data: PathBuf,
    pub config: PathBuf,
    pub cache: PathBuf,
    pub runtime: Option<PathBuf>,
    /// `/var/lib/flatpak`
    pub system: PathBuf,
}
impl Host {
    pub fn new() -> Option<Self> {
        let b = directories::BaseDirs::new()?;
        Some(Self {
            home: b.home_dir().canonicalize().ok()?,
            data: b.data_local_dir().into(),
            config: b.config_dir().into(),
            cache: b.cache_dir().into(),
            runtime: b.runtime_dir().map(Path::to_owned),
            system: "/var/lib/flatpak".into(),
        })
    }
    fn user(&self) -> PathBuf {
        self.data.join("flatpak")
    }
    fn place(&self, name: &str) -> Option<PathBuf> {
        if name == "host" {
            return Some("/".into());
        }
        if name.starts_with('/') {
            return Some(name.into());
        }
        let (first, rest) = name.split_once('/').unwrap_or((name, ""));
        let base = match first {
            "home" | "~" => &self.home,
            "xdg-data" => &self.data,
            "xdg-config" => &self.config,
            "xdg-cache" => &self.cache,
            _ => return None,
        };
        Some(base.join(rest))
    }
}

/// A value from a key file such as the ones in `overrides`.
fn value<'a>(text: &'a str, group: &str, key: &str) -> Option<&'a str> {
    let mut inside = false;
    text.lines().map(str::trim).find_map(|l| {
        if let Some(name) = l.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
            inside = name == group
        }
        let (k, v) = l.split_once('=').filter(|_| inside)?;
        (k.trim() == key).then_some(v.trim())
    })
}
/// Splits a list at `;` and removes the escapes of the key file.
fn list(text: &str) -> Vec<String> {
    let mut out = vec![String::new()];
    let mut chars = text.chars();
    while let Some(c) = chars.next() {
        match c {
            ';' => out.push(String::new()),
            '\\' => out.last_mut().unwrap().extend(match chars.next() {
                Some('s') => Some(' '),
                Some('n') => Some('\n'),
                Some('t') => Some('\t'),
                Some('r') => Some('\r'),
                c => c,
            }),
            c => out.last_mut().unwrap().push(c),
        }
    }
    out.retain(|s| !s.is_empty());
    out
}
/// Allowed and denied places in the order in which Flatpak merges them.
#[derive(Default)]
struct Grants(Vec<(String, Access)>);
impl Grants {
    fn add(&mut self, text: &str) {
        for item in list(value(text, "Context", "filesystems").unwrap_or_default()) {
            let (item, denied) = match item.strip_prefix('!') {
                Some(rest) => (rest, true),
                None => (item.as_str(), false),
            };
            let mut name = String::new();
            let mut suffix = "";
            let mut chars = item.char_indices();
            while let Some((i, c)) = chars.next() {
                match c {
                    ':' => {
                        suffix = &item[i + 1..];
                        break;
                    }
                    '\\' => name.extend(chars.next().map(|(_, c)| c)),
                    c => name.push(c),
                }
            }
            if denied && name == "host" && suffix == "reset" {
                self.0.clear();
                continue;
            }
            let access = match suffix {
                _ if denied => Access::None,
                "ro" => Access::Read,
                _ => Access::Write,
            };
            self.0.retain(|(n, _)| *n != name);
            self.0.push((name, access))
        }
    }
    /// The deepest folder that covers the path decides, like the order of the mounts does.
    fn access(&self, host: &Host, path: &Path) -> Access {
        let real = |p: &Path| p.canonicalize().unwrap_or_else(|_| p.into());
        let path = real(path);
        if path.starts_with(private(&host.home)) {
            return Access::Write;
        }
        self.0
            .iter()
            .filter_map(|(name, access)| {
                let place = real(&host.place(name)?);
                path.starts_with(&place)
                    .then(|| (place.components().count(), *access))
            })
            .max()
            .map_or(Access::None, |(_, access)| access)
    }
    /// The start script of the package ends with an error if one of these is allowed.
    fn refused(&self, host: &Host) -> bool {
        self.0.iter().any(|(name, access)| {
            *access != Access::None
                && (name == "home"
                    || name == "host"
                    || homes(&host.home).iter().any(|h| h == Path::new(name)))
        })
    }
}

/// Flatpak never shares these, its programs have their own.
fn reserved(path: &Path) -> bool {
    let mut parts = path.components().skip(1).map(Component::as_os_str);
    let first = parts.next().and_then(|p| p.to_str()).unwrap_or_default();
    let second = parts.next().and_then(|p| p.to_str());
    [
        "app", "dev", "etc", "proc", "usr", "bin", "sbin", "lib", "lib32", "lib64",
    ]
    .contains(&first)
        || first == "run" && matches!(second, Some("flatpak" | "host"))
}

/// Highest version of the C library that is named in a program or library, 41 stands for 2.41.
fn glibc(bytes: &[u8]) -> Option<u32> {
    const NAME: &[u8] = b"GLIBC_2.";
    bytes
        .windows(NAME.len())
        .enumerate()
        .filter(|(_, part)| *part == NAME)
        .filter_map(|(at, _)| {
            let rest = &bytes[at + NAME.len()..];
            let digits = rest.iter().take_while(|b| b.is_ascii_digit()).count();
            std::str::from_utf8(&rest[..digits.min(4)])
                .ok()?
                .parse()
                .ok()
        })
        .max()
}
fn own_glibc() -> Option<u32> {
    static NEED: OnceLock<Option<u32>> = OnceLock::new();
    *NEED.get_or_init(|| {
        glibc(&library::read_bytes(
            Path::new("/proc/self/exe"),
            512 << 20,
        )?)
    })
}

/// What can be told about the sandbox without touching it.
#[derive(Clone, Debug, PartialEq)]
pub struct State {
    /// `None` if the permissions of the package were not found.
    pub access: Option<(Access, Access)>,
    /// The program lies in a folder that Flatpak never shares.
    pub reserved: bool,
    /// Steam itself does not start with the present permissions.
    pub refused: bool,
    /// Versions of the C library, needed and present, if the program cannot run inside.
    pub too_old: Option<(u32, u32)>,
    /// Steam runs with permissions from before the last change.
    pub restart: bool,
}
impl State {
    pub fn shared(&self) -> bool {
        self.access.is_some_and(enough)
    }
}
fn enough((program, data): (Access, Access)) -> bool {
    program >= Access::Read && data == Access::Write
}
pub fn state(host: &Host, program: &Path, data: &Path) -> State {
    state_for(host, program, data, own_glibc())
}
fn state_for(host: &Host, program: &Path, data: &Path, needs: Option<u32>) -> State {
    let read = |path: PathBuf| library::read_text(&path, 1 << 20);
    let user = host.user();
    let metadata = |base: &Path| read(base.join(format!("app/{ID}/current/active/metadata")));
    let (own, by_user) = match metadata(&user) {
        Some(text) => (Some(text), true),
        None => (metadata(&host.system), false),
    };
    let both = |g: &Grants| (g.access(host, program), g.access(host, data));
    let mut grants = Grants::default();
    let mut too_old = None;
    if let Some(text) = &own {
        grants.add(text);
        let system = (!by_user).then_some(&host.system);
        for base in system.into_iter().chain([&user]) {
            for name in ["global", ID] {
                grants.add(&read(base.join("overrides").join(name)).unwrap_or_default())
            }
        }
        let has = value(text, "Application", "runtime").and_then(|name| {
            [&user, &host.system].into_iter().find_map(|base| {
                let lib = format!("runtime/{name}/active/files/lib/x86_64-linux-gnu/libc.so.6");
                glibc(&library::read_bytes(&base.join(lib), 64 << 20)?)
            })
        });
        too_old = needs.zip(has).filter(|(needs, has)| needs > has);
    }
    let access = own.is_some().then(|| both(&grants));
    let running = || {
        let dir = host.runtime.as_ref()?.join(".flatpak");
        library::entries(&dir)
            .filter(|d| {
                read(d.join("pid")).is_some_and(|pid| {
                    pid.trim().parse::<u32>().is_ok()
                        && Path::new("/proc").join(pid.trim()).exists()
                })
            })
            .filter_map(|d| read(d.join("info")))
            .find(|info| value(info, "Application", "name") == Some(ID))
    };
    let restart = access.is_some_and(enough)
        && running().is_some_and(|info| {
            let mut now = Grants::default();
            now.add(&info);
            !enough(both(&now))
        });
    State {
        access,
        reserved: [program, data].iter().any(|p| reserved(p)),
        refused: grants.refused(host),
        too_old,
        restart,
    }
}
/// Places of this program that the user has allowed.
pub fn granted(host: &Host) -> Vec<PathBuf> {
    let mut grants = Grants::default();
    let file = host.user().join("overrides").join(ID);
    grants.add(&library::read_text(&file, 1 << 20).unwrap_or_default());
    grants
        .0
        .iter()
        .filter(|(_, access)| *access != Access::None)
        .filter_map(|(name, _)| host.place(name))
        .filter(|p| p.ends_with("dlss-manager"))
        .collect()
}

fn argument(flag: &str, path: &Path, suffix: &str) -> String {
    let path = path.to_string_lossy();
    let path = path.replace('\\', "\\\\").replace(':', "\\:");
    format!(" {flag}='{}{suffix}'", path.replace('\'', "'\"'\"'"))
}
/// For the user to run. This program never changes permissions.
pub fn allow(program: &Path, data: &Path) -> String {
    format!(
        "flatpak override --user{}{} {ID}",
        argument("--filesystem", program, ":ro"),
        argument("--filesystem", data, "")
    )
}
pub fn revoke<'a>(paths: impl IntoIterator<Item = &'a Path>) -> String {
    let all: String = paths
        .into_iter()
        .map(|p| argument("--nofilesystem", p, ""))
        .collect();
    format!("flatpak override --user{all} {ID}")
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fs;

    fn write(path: PathBuf, text: impl AsRef<[u8]>) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap()
    }
    struct Setup {
        _tmp: tempfile::TempDir,
        host: Host,
        app: PathBuf,
        data: PathBuf,
    }
    fn setup() -> Setup {
        let tmp = tempfile::tempdir().unwrap();
        let base = tmp.path().canonicalize().unwrap();
        let home = base.join("home/anna");
        let host = Host {
            data: home.join(".local/share"),
            config: home.join(".config"),
            cache: home.join(".cache"),
            runtime: Some(base.join("run")),
            system: base.join("system"),
            home: home.clone(),
        };
        let app = home.join(".local/bin/dlss-manager");
        let data = host.data.join("dlss-manager");
        write(app.clone(), "");
        fs::create_dir_all(&data).unwrap();
        write(
            base.join("system/app")
                .join(ID)
                .join("current/active/metadata"),
            "[Application]\nname=com.valvesoftware.Steam\nruntime=org.freedesktop.Platform/x86_64/26.08\n\n[Context]\nshared=network;\nfilesystems=/mnt;xdg-music:ro;xdg-config/MangoHud:ro;\npersistent=.;\n",
        );
        Setup {
            _tmp: tmp,
            host,
            app,
            data,
        }
    }
    impl Setup {
        fn state(&self) -> State {
            state_for(&self.host, &self.app, &self.data, Some(39))
        }
        fn allow(&self, base: &Path, name: &str, filesystems: &str) {
            let text = format!("[Context]\nfilesystems={filesystems}\n");
            write(base.join("overrides").join(name), text)
        }
    }
    #[test]
    fn permissions_are_merged_like_flatpak_does() {
        use Access::{None as No, Read, Write};
        let t = setup();
        let user = t.host.user();
        let (app, data) = (t.app.to_str().unwrap(), t.data.to_str().unwrap());
        assert_eq!(t.state().access, Some((No, No)));
        t.allow(&user, ID, &format!("{app}:ro;{data};"));
        assert!(t.state().shared() && !t.state().refused);
        assert_eq!(granted(&t.host), [t.app.clone(), t.data.clone()]);
        // Taken back, the entry stays as a denied one.
        t.allow(&user, ID, &format!("!{app};!{data};"));
        assert_eq!(t.state().access, Some((No, No)));
        assert!(granted(&t.host).is_empty());
        // Other names for the same places, and the deepest one decides.
        t.allow(&user, ID, "~/.local/bin:ro;xdg-data/dlss-manager:create;");
        assert_eq!(t.state().access, Some((Read, Write)));
        t.allow(&user, ID, "~/.local;xdg-data/dlss-manager:ro;");
        assert_eq!(t.state().access, Some((Write, Read)));
        // The user's file wins over the ones of the system.
        t.allow(&t.host.system, "global", &format!("{app};{data};"));
        t.allow(&user, ID, &format!("!{data};"));
        assert_eq!(t.state().access, Some((Write, No)));
        t.allow(&user, "global", "!host:reset;");
        t.allow(&user, ID, "");
        assert_eq!(t.state().access, Some((No, No)));
        // Steam refuses these two.
        for name in ["home", "host:ro", t.host.home.to_str().unwrap()] {
            t.allow(&user, ID, name);
            assert!(t.state().refused, "{name}");
        }
        t.allow(&user, ID, "!home;~/.local;");
        assert!(!t.state().refused && t.state().shared());
        fs::remove_dir_all(t.host.system.join("app")).unwrap();
        assert_eq!(t.state().access, None);
    }
    #[test]
    fn names_what_keeps_the_launcher_from_running() {
        let t = setup();
        t.allow(&t.host.user(), ID, "~/.local/bin:ro;xdg-data/dlss-manager;");
        let libc = "runtime/org.freedesktop.Platform/x86_64/26.08/active/files/lib/x86_64-linux-gnu/libc.so.6";
        let libc = t.host.system.join(libc);
        write(
            libc.clone(),
            b"\0GLIBC_2.4\0GLIBC_2.38\0GLIBC_PRIVATE\0GLIBC_2.x",
        );
        assert_eq!(t.state().too_old, Some((39, 38)));
        write(libc, b"GLIBC_2.41");
        assert_eq!(t.state().too_old, None);
        // A running Steam keeps the permissions of its start.
        let run = t.host.runtime.clone().unwrap().join(".flatpak/77");
        let info = |rights: &str| {
            format!("[Application]\nname={ID}\n[Context]\nfilesystems=/mnt;{rights}\n")
        };
        write(run.join("info"), info(""));
        write(run.join("pid"), std::process::id().to_string());
        assert!(t.state().restart);
        write(run.join("info"), info("~/.local;"));
        assert!(!t.state().restart);
        write(run.join("info"), info(""));
        write(run.join("pid"), "4294967295");
        assert!(!t.state().restart);

        assert!(reserved(Path::new("/usr/bin/dlss-manager")));
        assert!(reserved(Path::new("/run/host/x")) && !reserved(Path::new("/run/media/x")));
    }
    #[test]
    fn commands_survive_odd_paths() {
        let line = allow(Path::new("/a b/it's:x"), Path::new("/d"));
        let words = crate::starter::words(&line);
        assert_eq!(
            words[2..],
            [
                "--user",
                "--filesystem=/a b/it's\\:x:ro",
                "--filesystem=/d",
                ID
            ]
        );
        // The same text in the form in which Flatpak stores it.
        let mut g = Grants::default();
        g.add("[Context]\nfilesystems=/a b/it's\\\\:x:ro;/c\\;d;\n");
        assert_eq!(
            g.0,
            [
                ("/a b/it's:x".to_owned(), Access::Read),
                ("/c;d".to_owned(), Access::Write)
            ]
        );
        assert_eq!(
            revoke([Path::new("/a"), Path::new("/b")]),
            "flatpak override --user --nofilesystem='/a' --nofilesystem='/b' com.valvesoftware.Steam"
        );
        for text in ["\\", "a\\", ":", "!:x", "!"] {
            Grants::default().add(&format!("[Context]\nfilesystems={text}"));
        }
    }
    #[test]
    fn paths_lead_out_of_the_sandbox() {
        let t = setup();
        let home = &t.host.home;
        let inside = home.join(".local/share/Steam/steamapps");
        let real = private(home).join(".local/share/Steam/steamapps");
        assert_eq!(outside(home, &inside), inside);
        fs::create_dir_all(&real).unwrap();
        assert_eq!(outside(home, &inside), inside);
        write(real.join("libraryfolders.vdf"), "");
        assert_eq!(outside(home, &inside), real);
        assert_eq!(outside(home, &real), real);
        assert_eq!(outside(home, Path::new("/mnt/x")), Path::new("/mnt/x"));
        assert_eq!(aliases(home, &real), [inside]);
        assert!(aliases(home, Path::new("/mnt/x")).is_empty());
        let old = Path::new("/var/home/anna");
        assert_eq!(
            aliases(old, &private(old).join("x"))[1],
            Path::new("/home/anna/x")
        );

        let get = |list: &'static [(&str, &str)]| {
            shared(move |k| list.iter().find(|(n, _)| *n == k).map(|(_, v)| v.into()))
        };
        assert_eq!(get(&[("HOME", "/h")]), None);
        assert_eq!(
            get(&[("FLATPAK_ID", ID), ("HOME", "/h")]).unwrap(),
            Path::new("/h/.local/share")
        );
        assert_eq!(
            get(&[
                ("FLATPAK_ID", ID),
                ("HOME", "/h"),
                ("HOST_XDG_DATA_HOME", "/d")
            ])
            .unwrap(),
            Path::new("/d")
        );
    }
}
