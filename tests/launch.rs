//! Runs the real launcher with its own data folder and stand-ins for the notification tools.
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    fs,
    os::unix::fs::symlink,
    path::{Path, PathBuf},
    process::Command,
};
#[path = "../src/testpe.rs"]
mod testpe;

const DLL: &str = "nvngx_dlss.dll";
fn sha(data: &[u8]) -> String {
    format!("{:x}", Sha256::digest(data))
}
struct Setup {
    tmp: tempfile::TempDir,
    data: PathBuf,
    game: PathBuf,
    id: String,
}
struct Run {
    output: String,
    started: bool,
    message: String,
    report: Value,
}
impl Run {
    fn outcome(&self) -> &str {
        self.report["outcome"].as_str().unwrap_or_default()
    }
    #[track_caller]
    fn blocked(&self, reason: &str) {
        assert!(!self.started, "{}", self.output);
        assert_eq!(self.outcome(), "blocked");
        assert!(self.message.contains("Spielstart angehalten"));
        assert!(self.message.contains(reason), "{}", self.message);
    }
    #[track_caller]
    fn reduced(&self, reason: &str) {
        assert!(self.started, "{}", self.message);
        assert_eq!(self.outcome(), "reduced");
        assert!(self.message.contains(reason), "{}", self.message);
    }
}
/// Written by a separate process. A descriptor open for writing here could be copied into a program
/// that another test is starting, and the script would then be "busy" when it is needed.
fn tool(dir: &Path, name: &str, script: &str) {
    let status = Command::new("/bin/sh")
        .args([
            "-c",
            "printf '#!/bin/sh\\n%s\\n' \"$2\" > \"$1\" && chmod 755 \"$1\"",
            "sh",
        ])
        .arg(dir.join(name))
        .arg(script)
        .status()
        .unwrap();
    assert!(status.success());
}
fn setup(active: Value) -> Setup {
    let tmp = tempfile::tempdir().unwrap();
    let data = tmp.path().join("dlss-manager");
    let game = tmp.path().join("Mein Spiel");
    for dir in [&data.join("profiles"), &game, &tmp.path().join("bin")] {
        fs::create_dir_all(dir).unwrap();
    }
    tool(
        &tmp.path().join("bin"),
        "notify-send",
        "printf '%s\\n' \"$@\" > \"$NOTIFY_LOG\"",
    );
    let id = sha(game.as_os_str().as_encoded_bytes());
    let t = Setup {
        tmp,
        data,
        game,
        id,
    };
    t.write(json!({"schema":2,"root":t.game,"selected":"Demo","active":active,"profiles":{}}));
    t
}
impl Setup {
    fn file(&self) -> PathBuf {
        self.data.join(format!("profiles/{}.json", self.id))
    }
    fn write(&self, book: Value) {
        fs::write(self.file(), book.to_string()).unwrap()
    }
    fn journal(&self, state: &str, old: &str, new: &str) {
        self.journal_at("2026-01-01_00-00-00_0", state, old, new)
    }
    fn journal_at(&self, name: &str, state: &str, old: &str, new: &str) {
        let dir = self.data.join("backups").join(name);
        fs::create_dir_all(&dir).unwrap();
        let s =
            json!({"game":self.game,"state":state,"rows":[{"relative":DLL,"old":old,"new":new}]});
        fs::write(dir.join("journal.json"), s.to_string()).unwrap();
    }
    fn command(&self) -> Command {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_dlss-manager"));
        cmd.env("XDG_DATA_HOME", self.tmp.path())
            .env("NOTIFY_LOG", self.tmp.path().join("message"))
            .env("PATH", self.tmp.path().join("bin"))
            .env_remove("DXVK_FRAME_RATE")
            .args(["--run", &self.id]);
        cmd
    }
    fn run(&self) -> Run {
        self.run_command(self.command().args([
            "/bin/sh",
            "-c",
            "echo started limit=$DXVK_FRAME_RATE",
        ]))
    }
    fn run_command(&self, cmd: &mut Command) -> Run {
        let log = self.tmp.path().join("message");
        let _ = fs::remove_file(&log);
        let out = cmd.output().unwrap();
        let output = String::from_utf8(out.stdout).unwrap();
        let report = fs::read(self.data.join(format!("starts/{}.json", self.id)))
            .map(|b| serde_json::from_slice(&b).unwrap())
            .unwrap_or_default();
        Run {
            started: output.contains("started"),
            output,
            message: fs::read_to_string(log).unwrap_or_default(),
            report,
        }
    }
}
fn limit() -> Value {
    json!({"schema":2,"fps":60})
}

#[test]
fn complete_start_is_recorded_without_a_message() {
    let t = setup(limit());
    let r = t.run();
    assert_eq!(r.output, "started limit=60\n");
    assert_eq!(r.outcome(), "started");
    assert_eq!(r.report["profile"], "Demo");
    assert!(r.message.is_empty());
}
#[test]
fn missing_wrapper_is_left_out() {
    let t = setup(json!({"schema":2,"fps":60,"hud":true,"gamemode":true}));
    tool(&t.tmp.path().join("bin"), "gamemoderun", "exec \"$@\"");
    let r = t.run();
    r.reduced("MangoHud");
    assert_eq!(r.output, "started limit=60\n");
    assert!(!r.message.contains("GameMode"), "{}", r.message);
    assert!(r.message.contains("Mein Spiel"));
}
#[test]
fn incomplete_scan_blocks_only_file_bound_profiles() {
    let t = setup(limit());
    symlink("/nowhere", t.game.join(DLL)).unwrap();
    let r = t.run();
    r.reduced("nicht vollständig prüfen");
    assert_eq!(r.output, "started limit=\n");
    for active in [
        json!({"schema":2,"fg":"optiscaler"}),
        json!({"schema":2,"dlls":{(t.game.join(DLL).to_str().unwrap()):"x"}}),
    ] {
        let t = setup(active);
        symlink("/nowhere", t.game.join(DLL)).unwrap();
        t.run().blocked("nicht vollständig prüfen");
    }
}
#[test]
fn protected_game_never_starts_with_mods() {
    let t = setup(limit());
    fs::create_dir(t.game.join("EasyAntiCheat")).unwrap();
    let r = t.run();
    r.reduced("Anti-Cheat");
    assert_eq!(r.output, "started limit=\n");
    // Swapped earlier, although the active profile does not mention it.
    fs::write(t.game.join(DLL), "ours").unwrap();
    t.journal("Angewendet", &sha(b"original"), &sha(b"ours"));
    t.run().blocked("Anti-Cheat");
    fs::write(t.game.join(DLL), "original").unwrap();
    t.run().reduced("Anti-Cheat");
    let t = setup(json!({"schema":2,"hdr":"truehdr"}));
    fs::create_dir(t.game.join("EasyAntiCheat")).unwrap();
    t.run().blocked("Anti-Cheat");
}
#[test]
fn protected_game_that_ships_a_formerly_swapped_version_starts() {
    let t = setup(json!({"schema":2}));
    fs::create_dir(t.game.join("EasyAntiCheat")).unwrap();
    fs::write(t.game.join(DLL), "b").unwrap();
    let (a, b) = (sha(b"a"), sha(b"b"));
    t.journal_at("2026-01-01_00-00-00_0", "Angewendet", &a, &b);
    t.run().blocked("Anti-Cheat");
    // Back to the original, later an update brings the same version.
    t.journal_at("2026-01-02_00-00-00_0", "Angewendet", &b, &a);
    let r = t.run();
    assert_eq!((r.started, r.outcome()), (true, "started"));
    assert!(r.message.is_empty(), "{}", r.message);
}
#[test]
fn pinned_version_must_match() {
    let dll = testpe::dll(DLL, [310, 9, 16, 0], b"");
    let mut t = setup(Value::Null);
    let path = t.game.join(DLL);
    let active = json!({"schema":2,"fps":60,"dlls":{(path.to_str().unwrap()):sha(&dll)}});
    t.write(json!({"schema":2,"root":t.game,"selected":"Demo","active":active,"profiles":{}}));
    fs::write(&path, &dll).unwrap();
    assert_eq!(t.run().outcome(), "started");
    fs::write(&path, testpe::dll(DLL, [310, 9, 17, 0], b"")).unwrap();
    t.run().blocked("Spielupdate");
    fs::remove_file(&path).unwrap();
    t.run().blocked(DLL);
    fs::rename(&t.game, t.tmp.path().join("moved")).unwrap();
    t.run().blocked("verschoben");
    t = setup(limit());
    fs::rename(&t.game, t.tmp.path().join("moved")).unwrap();
    t.run().reduced("verschoben");
}
#[test]
fn unfinished_swap_blocks() {
    let t = setup(limit());
    t.journal("Wechsel läuft", "a", "b");
    t.run().blocked("Sicherungen");
    t.journal("Vorbereitung", "a", "b");
    assert_eq!(t.run().outcome(), "started");
    let lock = fs::File::create(t.data.join("operation.lock")).unwrap();
    lock.lock().unwrap();
    t.run().blocked("wechselt gerade DLLs");
    drop(lock);
    assert_eq!(t.run().outcome(), "started");
}
#[test]
fn unusable_profile_data() {
    let t = setup(json!({"schema":2,"sr":"Z9"}));
    t.run().reduced("nicht lesbar");
    t.write(
        json!({"schema":2,"root":t.game,"selected":"Demo","profiles":{},
        "active":{"schema":2,"sr":"Z9","dlls":{"/x":"y"}}}),
    );
    t.run().blocked("nicht lesbar");
    t.write(json!({"schema":2,"root":t.game,"selected":"","active":null,"profiles":{}}));
    t.run().reduced("Kein Profil aktiv");
    fs::write(t.file(), "{ broken").unwrap();
    t.run().blocked("nicht lesbar");
    fs::remove_file(t.file()).unwrap();
    t.run().reduced("Kein gespeichertes Profil");
}
#[test]
fn unknown_program_is_reported() {
    let t = setup(limit());
    let r = t.run_command(t.command().arg("/nowhere/game"));
    r.blocked("/nowhere/game");
    let out = t.run_command(&mut t.command());
    out.blocked("Spielbefehl fehlt");
}
#[test]
fn falls_back_to_gdbus_and_survives_without_any_tool() {
    let t = setup(json!({"schema":2,"hud":true}));
    let bin = t.tmp.path().join("bin");
    fs::remove_file(bin.join("notify-send")).unwrap();
    t.run_command(t.command().args(["/bin/sh", "-c", "echo started"]))
        .report
        .as_object()
        .unwrap();
    tool(&bin, "gdbus", "printf '%s\\n' \"$@\" > \"$NOTIFY_LOG\"");
    let r = t.run();
    r.reduced("MangoHud");
    assert!(r.message.contains("org.freedesktop.Notifications.Notify"));
}
#[test]
fn keeps_inherited_dll_overrides() {
    let t = setup(json!({"schema":2,"fg":"optiscaler","proxy":"winmm"}));
    let r = t.run_command(
        t.command()
            .env("WINEDLLOVERRIDES", "dinput8=n,b;winmm=b")
            .args(["/bin/sh", "-c", "echo started \"$WINEDLLOVERRIDES\""]),
    );
    assert_eq!(r.output, "started dinput8=n,b;winmm=n,b\n");
}
