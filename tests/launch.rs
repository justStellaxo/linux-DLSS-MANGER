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
            .env("HOME", self.tmp.path())
            .env("XDG_STATE_HOME", self.tmp.path().join("state"))
            .env_remove("DXVK_NVAPI_LOG_LEVEL")
            .env_remove("DXVK_NVAPI_LOG_PATH")
            .env("NOTIFY_LOG", self.tmp.path().join("message"))
            .env("PATH", self.tmp.path().join("bin"))
            .env_remove("DXVK_CONFIG")
            .env_remove("DXVK_FRAME_RATE")
            .env_remove("PROTONPATH")
            .args(["--run", &self.id]);
        cmd
    }
    fn run(&self) -> Run {
        self.run_command(self.command().args([
            "/bin/sh",
            "-c",
            "echo started limit=$VKD3D_FRAME_RATE",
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
/// Records and logs of the runs so far, oldest first.
fn runs(t: &Setup) -> Vec<(PathBuf, Value)> {
    let folder = t.data.join("evidence").join(&t.id);
    let mut dirs: Vec<_> = fs::read_dir(folder)
        .map(|list| list.map(|e| e.unwrap().path()).collect())
        .unwrap_or_default();
    dirs.sort();
    dirs.into_iter()
        .map(|dir| {
            let record = fs::read(dir.join("run.json")).unwrap();
            (dir, serde_json::from_slice(&record).unwrap())
        })
        .collect()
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

/// A stand-in for a Proton build that prints what reaches the game.
fn proton(t: &Setup, version: &str, print: &str) -> PathBuf {
    let dir = t.tmp.path().join("Proton");
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("version"), format!("1765000000 {version}\n")).unwrap();
    tool(&dir, "proton", &format!("echo \"started {print}\""));
    dir.join("proton")
}
#[test]
fn options_follow_the_proton_that_really_starts() {
    let t = setup(json!({"schema":2,"fps":60,"sr":"K","mode":"quality"}));
    let print = "$DXVK_NVAPI_DRS_SETTINGS/$DXVK_CONFIG/$DXVK_FRAME_RATE";
    let limit = "dxgi.maxFrameRate=60;d3d9.maxFrameRate=60";
    for (version, drs, outcome) in [
        (
            "GE-Proton11-20",
            "NGX_DLSS_SR_OVERRIDE=on,NGX_DLSS_SR_OVERRIDE_RENDER_PRESET_SELECTION=render_preset_K,NGX_DLSS_SR_MODE=2",
            "started",
        ),
        ("proton-9.0-4", "", "reduced"),
    ] {
        let program = proton(&t, version, print);
        let mut cmd = t.command();
        cmd.env("DXVK_CONFIG", "dxgi.syncInterval=1")
            .env("DXVK_FRAME_RATE", "30")
            .arg(program)
            .args(["waitforexitandrun", "/spiel/x.exe"]);
        let r = t.run_command(&mut cmd);
        assert_eq!(
            r.output,
            format!("started {drs}/dxgi.syncInterval=1;{limit}/\n")
        );
        assert_eq!(r.outcome(), outcome, "{}", r.message);
        if outcome == "reduced" {
            r.reduced("Proton 9.0-4 ist dafür zu alt");
        }
    }
}
#[test]
fn umu_names_its_proton_by_variable() {
    let t = setup(json!({"schema":2,"wayland":true}));
    tool(
        &t.tmp.path().join("bin"),
        "umu-run",
        "echo \"started $PROTON_ENABLE_WAYLAND\"",
    );
    let folder = proton(&t, "proton-11.0-3", "").parent().unwrap().to_owned();
    let start = |set: bool| {
        let mut cmd = t.command();
        if set {
            cmd.env("PROTONPATH", &folder);
        }
        t.run_command(cmd.args(["umu-run", "/spiel/x.exe"]))
    };
    let r = start(true);
    r.reduced("Wine Wayland");
    assert_eq!(r.output, "started \n");
    let r = start(false);
    assert_eq!((r.output.as_str(), r.outcome()), ("started 1\n", "started"));
}
#[test]
fn game_variables_stay_out_of_gamescope() {
    let t = setup(json!({
        "schema":2,"fg":"nv_vfg_vk","gamescope":true,"gamescope_width":1920,"gamescope_height":1080,
        "logs":"off"
    }));
    let bin = t.tmp.path().join("bin");
    symlink("/usr/bin/env", bin.join("env")).unwrap();
    tool(
        &bin,
        "gamescope",
        "echo \"outer=$NV_VFG_VK $*\"\nwhile [ \"$1\" != -- ]; do shift; done\nshift\nexec \"$@\"",
    );
    let r = t.run_command(
        t.command()
            .args(["/bin/sh", "-c", "echo started $NV_VFG_VK"]),
    );
    assert_eq!(
        r.output,
        "outer= -W 1920 -H 1080 -- env NV_VFG_VK=1 NV_VFG_VK_MULTIPLIER=2 /bin/sh -c echo started $NV_VFG_VK\nstarted 1\n"
    );
    assert_eq!(r.outcome(), "started");
}
#[test]
fn indicator_is_turned_off_once() {
    let t = setup(json!({"schema":2,"indicator":true}));
    let book = |active: Value| {
        t.write(json!({"schema":2,"root":t.game,"selected":"Demo","active":active,"profiles":{}}))
    };
    let start = || {
        let show = "echo \"started $DXVK_NVAPI_SET_NGX_DEBUG_OPTIONS\"";
        t.run_command(t.command().args(["/bin/sh", "-c", show]))
    };
    let on = "started DLSSIndicator=1024,DLSSGIndicator=2\n";
    assert_eq!(start().output, on);
    book(json!({"schema":2}));
    // A start that does not take place keeps the reminder.
    t.run_command(&mut t.command()).blocked("Spielbefehl fehlt");
    assert_eq!(start().output, "started DLSSIndicator=0,DLSSGIndicator=0\n");
    assert_eq!(start().output, "started \n");
}
/// The evaluation of such a run is tested in src/launch.rs, with the same logs.
#[test]
fn a_run_gets_its_own_logs() {
    let t = setup(json!({"schema":2,"sr":"K","fg":"nv_vfg_vk","wayland":true,"hud":true}));
    let fixture = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/evidence/nvapi64.log"
    );
    let write = "$DXVK_NVAPI_LOG_LEVEL\"\n/bin/cat \"$FIXTURE\" > \"$DXVK_NVAPI_LOG_PATH/nvapi64.log\"\n: \"";
    let program = proton(&t, "proton-11.0-3", write);
    let start = |set: &[(&str, &str)]| {
        let mut cmd = t.command();
        cmd.env("FIXTURE", fixture)
            .env("SteamAppId", "570")
            .envs(set.iter().copied())
            .arg(&program)
            .args(["waitforexitandrun", "/spiel/x.exe"]);
        t.run_command(&mut cmd)
    };
    assert_eq!(start(&[]).output, "started info\n");
    let (dir, record) = runs(&t).remove(0);
    let log = fs::read_to_string(dir.join("nvapi64.log")).unwrap();
    assert_eq!(log, fs::read_to_string(fixture).unwrap());
    assert_eq!(record["profile"], "Demo");
    assert_eq!(record["runner"]["kind"], "ValveProton");
    assert_eq!(record["steam"], "570");
    assert_eq!(record["programs"], json!(["x.exe"]));
    assert_eq!(record["requested"]["NV_VFG_VK"], "1");
    // Only wishes of the profile, and what was left out says why.
    assert!(!record["requested"].to_string().contains("LOG"));
    let skipped = record["skipped"].to_string();
    assert!(skipped.contains("MangoHud: nicht angefordert, weil es nicht installiert ist"));
    assert!(skipped.contains("Wine Wayland: nicht angefordert, weil Proton 11.0-3"));
    assert_eq!(record["skipped"].as_array().unwrap().len(), 2);

    // A log that is already set up stays as it is.
    let own = t.tmp.path().join("own");
    fs::create_dir(&own).unwrap();
    start(&[("DXVK_NVAPI_LOG_PATH", own.to_str().unwrap())]);
    let (dir, record) = runs(&t).remove(1);
    assert!(own.join("nvapi64.log").exists() && !dir.join("nvapi64.log").exists());
    assert_eq!(record["kept"]["DXVK_NVAPI_LOG_PATH"], json!(own));
    for _ in 0..5 {
        start(&[]);
    }
    assert_eq!(runs(&t).len(), 5);
    assert!(!dir.exists());
}
#[test]
fn logs_never_keep_a_game_from_starting() {
    // No folder can be created here.
    let t = setup(limit());
    fs::write(t.data.join("evidence"), "").unwrap();
    let r = t.run();
    assert_eq!((r.started, r.outcome()), (true, "started"));
    assert!(r.message.is_empty());
    // A start that fails leaves no run behind, and neither does a profile without a wish.
    let t = setup(limit());
    t.run_command(t.command().arg("/nowhere/game"))
        .blocked("/nowhere/game");
    assert!(runs(&t).is_empty());
    let t = setup(json!({"schema":2}));
    assert_eq!(t.run().outcome(), "started");
    assert!(runs(&t).is_empty());
    let t = setup(json!({"schema":2,"fps":60,"logs":"off"}));
    assert_eq!(t.run().output, "started limit=60\n");
    assert!(runs(&t).is_empty());
}
/// Inside a Flatpak `XDG_DATA_HOME` is a folder of its own, the one of the user has another name.
#[test]
fn inside_a_flatpak_the_data_folder_of_the_app_counts() {
    let t = setup(limit());
    let private = t.tmp.path().join("private");
    let command = |id: &str, shared: &Path| {
        let mut cmd = t.command();
        cmd.env("FLATPAK_ID", id)
            .env("XDG_DATA_HOME", &private)
            .env("HOST_XDG_DATA_HOME", shared)
            .args(["/bin/echo", "gestartet"]);
        cmd
    };
    let steam = "com.valvesoftware.Steam";
    let out = command(steam, t.tmp.path()).output().unwrap();
    assert!(String::from_utf8_lossy(&out.stdout).contains("gestartet"));
    assert!(
        t.data
            .join("starts")
            .join(format!("{}.json", t.id))
            .exists()
    );

    // Without permission Flatpak leaves an empty folder with the same name.
    let hidden = t.tmp.path().join("hidden");
    fs::create_dir_all(hidden.join("dlss-manager")).unwrap();
    let refused = |id: &str| {
        let out = command(id, &hidden).output().unwrap();
        assert!(!out.status.success() && out.stdout.is_empty());
        let message = fs::read_to_string(t.tmp.path().join("message")).unwrap();
        assert!(message.contains("Flatpak") && message.contains("sieht die Profile nicht"));
        message
    };
    assert!(refused(steam).contains("Steam läuft als Flatpak"));
    let message = refused("com.heroicgameslauncher.hgl");
    assert!(message.contains("(com.heroicgameslauncher.hgl)") && !message.contains("Steam läuft"));
    assert!(!private.exists());
    assert_eq!(
        fs::read_dir(hidden.join("dlss-manager")).unwrap().count(),
        0
    );
}
