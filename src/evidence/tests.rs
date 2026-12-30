use super::*;
use std::os::unix::fs::{PermissionsExt, symlink};

// Synthetic, see tests/fixtures/evidence/README.md.
const NVAPI: &str = include_str!("../../tests/fixtures/evidence/nvapi64.log");
const VFG: &str = include_str!("../../tests/fixtures/evidence/vfg-layer.log");
const HDR: &str = include_str!("../../tests/fixtures/evidence/hdr-layer.log");

struct Game {
    tmp: tempfile::TempDir,
    root: PathBuf,
    steam: Option<&'static str>,
}
impl Game {
    fn new() -> Self {
        let tmp = tempfile::tempdir().unwrap();
        let root = tmp.path().join("game");
        Self {
            tmp,
            root,
            steam: Some("570"),
        }
    }
    fn begin(&self, requested: &Env) -> (PathBuf, Env) {
        let record = Record {
            root: self.root.clone(),
            profile: "Qualität".into(),
            level: Level::Detail,
            requested: requested.clone(),
            ..Default::default()
        };
        self.start(record)
    }
    fn start(&self, record: Record) -> (PathBuf, Env) {
        let argv = ["/proton", "run", "Z:\\games\\Game (x64).exe"].map(OsString::from);
        let begun = begin(self.tmp.path(), record, &argv, &|key| match key {
            "SteamAppId" => self.steam.map(Into::into),
            "XDG_STATE_HOME" => Some(self.tmp.path().join("state").into()),
            "HOME" => Some("/home/u".into()),
            _ => None,
        });
        begun.unwrap().unwrap()
    }
    fn layer_log(&self, name: &str, text: &str) {
        let dir = self.tmp.path().join("state").join(name);
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("layer.log"), text).unwrap();
    }
    fn report(&self, index: usize) -> Report {
        report(self.tmp.path(), &self.root, index).unwrap().unwrap()
    }
}
fn env(pairs: &[(&str, &str)]) -> Env {
    pairs
        .iter()
        .map(|(k, v)| (k.to_string(), v.to_string()))
        .collect()
}
fn drs(value: &str) -> Env {
    env(&[("DXVK_NVAPI_DRS_SETTINGS", value)])
}
/// Fills in the current time, moved by some seconds.
fn dated(log: &str, shift: i64) -> String {
    let now = chrono::Utc::now() + chrono::Duration::seconds(shift);
    let format = "%Y-%m-%d %H:%M:%S";
    let local = now.with_timezone(&chrono::Local);
    log.replace("@LOCAL@", &local.format(format).to_string())
        .replace("@UTC@", &now.format(format).to_string())
}
fn state(report: &Report, what: &str) -> State {
    let check = report.checks.iter().find(|c| c.what == what);
    check
        .unwrap_or_else(|| panic!("{what}: {:?}", report.checks))
        .state
}
fn source(report: &Report) -> SourceState {
    report.sources[0].state
}
const SR: &str = "NGX_DLSS_SR_OVERRIDE=on";
const SR_NAME: &str = "Super Resolution, Vorgaben";

#[test]
fn driver_settings_are_compared_by_id() {
    let game = Game::new();
    let mut requested = drs(
        "NGX_DLSS_SR_OVERRIDE=on,NGX_DLSS_SR_OVERRIDE_RENDER_PRESET_SELECTION=render_preset_K,\
         NGX_DLSS_SR_MODE=2,NGX_DLSS_RR_OVERRIDE=on,NGX_DLSS_FG_OVERRIDE=on,SL_DLSS_OVERRIDE=on",
    );
    requested.insert(
        "DXVK_NVAPI_SET_NGX_DEBUG_OPTIONS".into(),
        "DLSSIndicator=1024,DLSSGIndicator=2".into(),
    );
    requested.insert("PROTON_DLSS_UPGRADE".into(), "1".into());
    let (dir, _) = game.begin(&requested);
    fs::write(dir.join("nvapi64.log"), dated(NVAPI, 1)).unwrap();
    let r = game.report(0);
    assert_eq!(source(&r), SourceState::Read);
    assert_eq!(state(&r, SR_NAME), State::Confirmed);
    assert_eq!(state(&r, "Super Resolution, Modell"), State::Confirmed);
    // The value handed out counts, not the one that was loaded.
    assert_eq!(state(&r, "Super Resolution, Modus"), State::Contradicted);
    // Loaded is not used.
    assert_eq!(state(&r, "Ray Reconstruction, Vorgaben"), State::NoEvidence);
    // Asked for without a value, and missing from the complete list.
    assert_eq!(state(&r, "Frame Generation, Vorgaben"), State::Contradicted);
    assert_eq!(state(&r, "Streamline, Vorgaben"), State::Contradicted);
    assert_eq!(state(&r, "DLSS-Anzeige im Spiel"), State::Confirmed);
    assert_eq!(
        state(&r, "Frame-Generation-Anzeige im Spiel"),
        State::NoEvidence
    );
    assert_eq!(state(&r, "GE / CachyOS Upgrade"), State::NoEvidence);
    let info = |what: &str| &r.findings.iter().find(|f| f.what == what).unwrap().value;
    assert_eq!(info("Grafikkarte"), "NVIDIA GeForce RTX 3080");
    assert_eq!(info("Treiber"), "620.73.04");
    assert_eq!(info("DXVK-NVAPI"), "v0.9.3 in Game (x64).exe");
    let check = r.checks.iter().find(|c| c.what == SR_NAME).unwrap();
    assert!(check.source.as_ref().unwrap().ends_with("nvapi64.log"));
    assert!(check.time.unwrap() >= r.record.started_ms / 1000);
}

#[test]
fn every_driver_setting_of_a_profile_is_known() {
    let mut p = profile::Profile {
        sr: 5,
        rr: 4,
        mode: 6,
        rr_mode: 6,
        streamline: true,
        nr: true,
        fg: 2,
        model: 1,
        ..Default::default()
    };
    let mut names = std::collections::BTreeSet::new();
    for dynamic in [false, true] {
        p.dynamic = dynamic;
        let plan = p.plan().unwrap();
        for item in plan.env["DXVK_NVAPI_DRS_SETTINGS"].split(',') {
            let (key, value) = item.split_once('=').unwrap();
            assert!(logs::drs(key, value).is_some(), "{item}");
            names.insert(key.to_owned());
        }
    }
    assert_eq!(names.len(), 18);
    // Older builds get the same settings by number.
    p.target_auto = true;
    let settings = |version: &str| -> BTreeMap<u32, u32> {
        let runner = support::tests::runner(crate::library::RunnerKind::ValveProton, version);
        let plan = p.plan_for(&runner).unwrap();
        let list = plan.env["DXVK_NVAPI_DRS_SETTINGS"].clone();
        list.split(',')
            .map(|item| {
                let (key, value) = item.split_once('=').unwrap();
                logs::drs(key, value).unwrap_or_else(|| panic!("{item}"))
            })
            .collect()
    };
    let new = settings("proton-11.0-3");
    assert_eq!(new.len(), 17);
    assert_eq!(settings("proton-10.0-4"), new);
    assert_eq!(settings("proton-10.0-1"), new);
    let target = "NGX_DLSSG_DYNAMIC_TARGET_FRAME_RATE";
    assert_eq!(logs::drs(target, "auto"), Some((0x10cf4125, 0x100_0000)));
    assert_eq!(
        logs::drs("0x10CF4125", "16777216"),
        logs::drs(target, "auto")
    );
    assert_eq!(logs::text(0x10cf4125, 0x100_0000), "automatisch");
    assert_eq!(
        logs::drs("0x10308298", "4"),
        logs::drs("NGX_DLSSG_MODE", "dynamic")
    );
    let preset = "NGX_DLSS_SR_OVERRIDE_RENDER_PRESET_SELECTION";
    for (number, letter) in [("11", "K"), ("12", "L"), ("13", "M")] {
        let (id, value) = logs::drs(preset, number).unwrap();
        assert_eq!(logs::text(id, value), letter);
        assert_eq!(
            logs::drs(preset, &format!("render_preset_{letter}")),
            Some((id, value))
        );
    }
    assert_eq!(logs::drs("0x1", "0x2"), Some((1, 2)));
    assert_eq!(logs::name(1), "Treibervorgabe 0x1");
    for (key, value) in [
        ("0x", "1"),
        ("0xg", "1"),
        ("NGX_NEW", "1"),
        (target, "x"),
        (preset, "auto"),
    ] {
        assert_eq!(logs::drs(key, value), None, "{key}={value}");
    }
    // The largest value a log can contain.
    assert_eq!(logs::text(0x104d6667, u32::MAX), u32::MAX.to_string());
    assert_eq!(logs::text(0x104d6667, 3), "3 (Faktor 4×)");
    let value = |k, v| logs::drs(k, v).unwrap().1;
    assert_eq!(value("NGX_DLSSG_MODE", "off"), 1);
    assert_eq!(value("NGX_DLSSG_MODE", "dynamic"), 4);
    assert_eq!(
        value(
            "NGX_DLSS_SR_OVERRIDE_RENDER_PRESET_SELECTION",
            "render_preset_Latest"
        ),
        0xff_ffff
    );
}

#[test]
fn missing_and_empty_logs_prove_nothing() {
    let game = Game::new();
    let (dir, _) = game.begin(&drs(SR));
    let r = game.report(0);
    assert_eq!(source(&r), SourceState::Missing);
    assert_eq!(state(&r, SR_NAME), State::NoEvidence);
    fs::write(dir.join("nvapi64.log"), "").unwrap();
    let r = game.report(0);
    assert_eq!(source(&r), SourceState::Empty);
    assert_eq!(state(&r, SR_NAME), State::NoEvidence);
}

#[test]
fn a_line_that_is_still_being_written_is_ignored() {
    let game = Game::new();
    let (dir, _) = game.begin(&drs(
        "NGX_DLSS_SR_OVERRIDE_RENDER_PRESET_SELECTION=render_preset_A",
    ));
    // Cut in the middle of 0x1f. Read as it is, it would look like the requested 0x1.
    let log = "---------- @LOCAL@ ----------\n\
        1.000:0120:0124:info:nvapi64:Applying the following DRS settings when requested by the application (1 total):\n\
        1.000:0120:0124:info:nvapi64:    0x10e41df3/Override DLSS-SR presets = 0x1";
    fs::write(dir.join("nvapi64.log"), dated(log, 1)).unwrap();
    let r = game.report(0);
    assert!(r.findings.is_empty());
    assert_eq!(state(&r, "Super Resolution, Modell"), State::NoEvidence);
}

#[test]
fn damaged_lines_do_not_hide_the_others() {
    let game = Game::new();
    let (dir, _) = game.begin(&drs(SR));
    let mut log = dated(NVAPI, 1).into_bytes();
    log.extend(
        b"\xff\xfe\x00:::::\n1.0:1:2:info:nvapi64:<-NvAPI_DRS_GetSetting (0x\xff/ = 0x): OK\n",
    );
    log.extend(b"1.0:1:2:info:nvapi64:    0x\n1.0:1:2:info:nvapi64:NvAPI Device: )\n");
    fs::write(dir.join("nvapi64.log"), log).unwrap();
    assert_eq!(state(&game.report(0), SR_NAME), State::Confirmed);
    for text in [
        "nvvfg[",
        "nvvfg[1] [x] info  y",
        "nvvfg[1] [1.0] \u{fc}\u{fc}\u{fc}\u{fc}",
        "nvvfg[1] [NaN] info  z",
    ] {
        let window = logs::Window {
            since: 0,
            until: None,
            steam: None,
            programs: &[],
        };
        assert!(logs::layer(text, Path::new("x"), &logs::VFG, &window).is_empty());
    }
}

#[test]
fn only_both_ends_of_a_huge_log_are_read() {
    let game = Game::new();
    let (dir, _) = game.begin(&drs("NGX_DLSS_SR_OVERRIDE=on,NGX_DLSS_RR_OVERRIDE=on"));
    let mut log = dated(NVAPI, 1);
    let noise = "1.000:0120:0124:info:nvapi64:<-NvAPI_D3D_SetSleepMode: OK\n";
    let line = |id: &str| {
        format!("9.000:0120:0130:info:nvapi64:<-NvAPI_DRS_GetSetting (0x{id}/x = 0x1): OK\n")
    };
    log.push_str(&noise.repeat(3 * HALF as usize / noise.len()));
    log.push_str(&line("10e41e06"));
    log.push_str(&noise.repeat(3 * HALF as usize / noise.len()));
    log.push_str(&line("10e41e02"));
    fs::write(dir.join("nvapi64.log"), log).unwrap();
    let r = game.report(0);
    assert_eq!(source(&r), SourceState::Partly);
    assert_eq!(state(&r, SR_NAME), State::Confirmed);
    assert_eq!(state(&r, "Ray Reconstruction, Vorgaben"), State::Confirmed);
    assert!(!r.findings.iter().any(|f| f.what == "Streamline, Vorgaben"));
}

#[test]
fn logs_from_before_the_run_do_not_count() {
    let game = Game::new();
    let (dir, _) = game.begin(&drs(SR));
    let path = dir.join("nvapi64.log");
    fs::write(&path, dated(NVAPI, -600)).unwrap();
    let r = game.report(0);
    assert!(r.findings.is_empty());
    assert_eq!(state(&r, SR_NAME), State::NoEvidence);
    fs::write(&path, dated(NVAPI, 1)).unwrap();
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(600);
    fs::File::options()
        .write(true)
        .open(&path)
        .unwrap()
        .set_modified(old)
        .unwrap();
    let r = game.report(0);
    assert_eq!(source(&r), SourceState::Older);
    assert_eq!(state(&r, SR_NAME), State::NoEvidence);
}

#[test]
fn two_runs_at_once_have_their_own_logs() {
    let game = Game::new();
    let (first, _) = game.begin(&drs(SR));
    let (second, _) = game.begin(&drs(SR));
    assert_ne!(first, second);
    fs::write(first.join("nvapi64.log"), dated(NVAPI, 1)).unwrap();
    assert_eq!(state(&game.report(0), SR_NAME), State::NoEvidence);
    assert_eq!(state(&game.report(1), SR_NAME), State::Confirmed);
    assert_eq!(game.report(1).total, 2);
    let mode = fs::metadata(&first).unwrap().permissions().mode();
    assert_eq!(mode & 0o777, 0o700);
}

#[test]
fn shared_layer_log_is_split_by_game_and_run() {
    let game = Game::new();
    let requested = env(&[("NV_VFG_VK", "1"), ("NV_VFG_VK_MULTIPLIER", "2")]);
    game.begin(&requested);
    game.layer_log("nv-vfg-vk", &dated(VFG, 1));
    let r = game.report(0);
    // 4× is from an earlier day, 3× and the refusal are from another game.
    assert_eq!(state(&r, "Video FG"), State::Confirmed);
    assert_eq!(state(&r, "Video FG, Faktor"), State::Confirmed);
    let on = r
        .findings
        .iter()
        .find(|f| f.confidence == Confidence::Observed)
        .unwrap();
    assert_eq!(on.value, "3300 Zwischenbilder erzeugt");
    assert!(!r.findings.iter().any(|f| f.what.contains("other.exe")));
    // The later run was started after these lines.
    game.layer_log("nv-vfg-vk", &dated(VFG, -30));
    assert_eq!(state(&game.report(0), "Video FG"), State::NoEvidence);
}

#[test]
fn layer_entries_of_unknown_games_stay_open() {
    let mut game = Game::new();
    let requested = env(&[("NV_VFG_VK", "1"), ("NV_VFG_VK_MULTIPLIER", "2")]);
    game.steam = None;
    game.begin(&requested);
    let log = dated(VFG, 1).replace("Game (x64).exe", "helper.exe");
    game.layer_log("nv-vfg-vk", &log);
    let r = game.report(0);
    assert_eq!(state(&r, "Video FG"), State::NoEvidence);
    assert_eq!(state(&r, "Video FG, Faktor"), State::NoEvidence);
    assert!(!r.findings.is_empty());
    assert!(
        r.findings
            .iter()
            .all(|f| f.confidence == Confidence::Unclear)
    );
}

#[test]
fn layers_that_refuse_or_do_nothing() {
    let log = |lines: &str| {
        let game = Game::new();
        game.begin(&env(&[("NV_VFG_VK", "1")]));
        let start = "nvvfg[7] [1.0] info  nv-vfg-vk 0.1.0 in a.exe (steam:570), @UTC@ UTC\n";
        game.layer_log("nv-vfg-vk", &dated(&format!("{start}{lines}"), 1));
        state(&game.report(0), "Video FG")
    };
    let with = "nvvfg[7] [2.0] info  device 1 swapchain 1: 1x1 A B with frame generation (2x)\n";
    let without = "nvvfg[7] [2.0] info  device 1 swapchain 1: 1x1 A B without frame generation, reason=no-sdk: x\n";
    let end =
        "nvvfg[7] [3.0] info  device 1 swapchain 1 destroyed: frames_generated=0 multiplier=2\n";
    let off = "nvvfg[7] [1.0] info  settings: enabled=off multiplier=2\n";
    assert_eq!(log(""), State::NoEvidence);
    assert_eq!(log(with), State::Confirmed);
    assert_eq!(log(without), State::Contradicted);
    assert_eq!(log(&format!("{without}{with}")), State::Confirmed);
    assert_eq!(log(&format!("{with}{end}")), State::Contradicted);
    assert_eq!(log(&format!("{off}{with}")), State::Contradicted);
}

#[test]
fn hdr_output_alone_does_not_prove_truehdr() {
    let game = Game::new();
    // Together with Video FG the layer is enabled by name.
    let requested = env(&[
        ("VK_INSTANCE_LAYERS", "VK_LAYER_NVHDRVK_sdr_to_hdr"),
        ("NV_HDR_VK_PEAK_NITS", "800"),
        ("NV_HDR_VK_SATURATION", "0"),
    ]);
    game.begin(&requested);
    let full = dated(HDR, 1);
    game.layer_log("nv-hdr-vk", &full);
    let r = game.report(0);
    assert_eq!(state(&r, "TrueHDR"), State::Confirmed);
    assert_eq!(state(&r, "TrueHDR, Sättigung"), State::Confirmed);
    let nits = "TrueHDR, Spitzenhelligkeit in Nits";
    assert_eq!(state(&r, nits), State::Contradicted);
    let last = full.trim_end().rfind('\n').unwrap() + 1;
    game.layer_log("nv-hdr-vk", &full[..last]);
    assert_eq!(state(&game.report(0), "TrueHDR"), State::NoEvidence);
    let failed = "nvhdr[200] [907.0] warn  device 1: no TrueHDR table for x: SDR is shown inside HDR instead\n";
    game.layer_log("nv-hdr-vk", &format!("{}{failed}", &full[..last]));
    assert_eq!(state(&game.report(0), "TrueHDR"), State::Contradicted);
}

#[test]
fn smooth_motion_log_is_kept_but_not_read() {
    let game = Game::new();
    let requested = env(&[("NVPRESENT_ENABLE_SMOOTH_MOTION", "1")]);
    let (_, extra) = game.begin(&requested);
    assert_eq!(extra["NVPRESENT_LOG_LEVEL"], "4");
    fs::write(&extra["NVPRESENT_LOG_FILE"], "Smooth Motion enabled\n").unwrap();
    let r = game.report(0);
    assert_eq!(r.sources[1].state, SourceState::NotEvaluated);
    assert_eq!(state(&r, "Smooth Motion"), State::NoEvidence);
}

#[test]
fn links_are_not_followed() {
    let game = Game::new();
    let (dir, _) = game.begin(&drs(SR));
    let outside = game.tmp.path().join("outside");
    fs::create_dir(&outside).unwrap();
    fs::write(outside.join("nvapi64.log"), dated(NVAPI, 1)).unwrap();
    symlink(outside.join("nvapi64.log"), dir.join("nvapi64.log")).unwrap();
    let r = game.report(0);
    assert_eq!(source(&r), SourceState::Unreadable);
    assert_eq!(state(&r, SR_NAME), State::NoEvidence);
    // A linked run folder is neither listed nor cleaned up.
    let folder = dir.parent().unwrap();
    symlink(&outside, folder.join("9999999999999-1-00")).unwrap();
    assert_eq!(game.report(0).total, 1);
    for _ in 0..KEEP {
        game.begin(&drs(SR));
    }
    assert!(outside.join("nvapi64.log").exists());
    assert_eq!(game.report(0).total, KEEP);
    assert!(!dir.exists());
    fs::rename(folder, game.tmp.path().join("moved")).unwrap();
    symlink(game.tmp.path().join("moved"), folder).unwrap();
    assert!(report(game.tmp.path(), &game.root, 0).is_err());
}

#[test]
fn unreadable_folders_are_reported() {
    let game = Game::new();
    assert!(report(game.tmp.path(), &game.root, 0).unwrap().is_none());
    let (dir, _) = game.begin(&drs(SR));
    let folder = dir.parent().unwrap();
    // Permissions do not stop root.
    if fs::metadata("/proc/self").unwrap().uid() == 0 {
        return;
    }
    for path in [folder, &dir] {
        fs::set_permissions(path, fs::Permissions::from_mode(0o000)).unwrap();
        assert!(report(game.tmp.path(), &game.root, 0).is_err());
        fs::set_permissions(path, fs::Permissions::from_mode(0o700)).unwrap();
    }
    fs::write(dir.join(RECORD), "{").unwrap();
    assert!(report(game.tmp.path(), &game.root, 0).is_err());
}

#[test]
fn variables_respect_the_user_and_the_container() {
    let game = Game::new();
    let tmp = game.tmp.path();
    let record = |level, requested| Record {
        root: game.root.clone(),
        level,
        requested,
        ..Default::default()
    };
    let requested = env(&[("NVPRESENT_ENABLE_SMOOTH_MOTION", "1")]);
    let argv = [OsString::from("./game")];
    let user = |key: &str| (key == "DXVK_NVAPI_LOG_PATH").then(|| OsString::from("/own"));
    let start = |r| begin(tmp, r, &argv, &user).unwrap();
    let (_, set) = start(record(Level::Basic, requested.clone())).unwrap();
    assert!(!set.contains_key("DXVK_NVAPI_LOG_PATH"));
    assert_eq!(set["DXVK_NVAPI_LOG_LEVEL"], "info");
    assert!(!set.contains_key("NVPRESENT_LOG_LEVEL"));
    assert_eq!(game.report(0).record.kept, env(&[(NVAPI_PATH, "/own")]));
    assert!(start(record(Level::Off, requested.clone())).is_none());
    assert!(start(record(Level::Basic, Env::new())).is_none());

    let mut record = record(Level::Basic, requested);
    let share =
        |key: &str| (key == "PRESSURE_VESSEL_FILESYSTEMS_RW").then(|| OsString::from("/hdd"));
    let dir = Path::new("/data/evidence/1");
    let set = variables(&mut record, dir, &share).unwrap();
    assert_eq!(
        set["PRESSURE_VESSEL_FILESYSTEMS_RW"],
        "/hdd:/data/evidence/1"
    );
    assert!(shared_with_container(dir, Some(Path::new("/data"))));
    assert!(!shared_with_container(dir, Some(Path::new("/"))));
    assert!(shared_with_container(Path::new("/home/u/x"), None));
    assert_eq!(programs(&argv), ["game"]);
}

fn reason<'a>(report: &'a Report, what: &str) -> &'a Reason {
    let check = report.checks.iter().find(|c| c.what == what);
    &check
        .unwrap_or_else(|| panic!("{what}: {:?}", report.checks))
        .reason
}

#[test]
fn a_log_that_the_user_redirects_is_named() {
    let game = Game::new();
    for (argv, key) in [
        ("DXVK_NVAPI_LOG_PATH=/own", NVAPI_PATH),
        ("DXVK_NVAPI_LOG_LEVEL=none", NVAPI_LEVEL),
    ] {
        let record = Record {
            root: game.root.clone(),
            requested: drs(SR),
            ..Default::default()
        };
        // Set in the start options, between the launcher and the game.
        let argv = ["env", argv, "/proton", "run", "a.exe"].map(OsString::from);
        let (_, set) = begin(game.tmp.path(), record, &argv, &|_| None)
            .unwrap()
            .unwrap();
        assert!(!set.contains_key(key));
        let r = game.report(0);
        assert_eq!(state(&r, SR_NAME), State::NoEvidence);
        let reason = reason(&r, SR_NAME);
        assert!(reason.text.contains(key) && reason.help.contains("entfernen"));
    }
}

#[test]
fn linux_games_have_no_dxvk_nvapi_log() {
    let game = Game::new();
    let record = Record {
        root: game.root.clone(),
        runner: Runner::native(),
        requested: env(&[("__NGX_SHOW_INDICATOR", "1024"), ("NV_VFG_VK", "1")]),
        skipped: vec!["DLSS-Vorgaben: nicht angefordert, weil …".into()],
        ..Default::default()
    };
    let (_, set) = game.start(record);
    assert!(set.is_empty(), "{set:?}");
    game.layer_log("nv-vfg-vk", &dated(VFG, 1));
    let r = game.report(0);
    assert_eq!(state(&r, "Video FG"), State::Confirmed);
    assert_eq!(state(&r, "DLSS-Anzeige im Spiel"), State::NoEvidence);
    assert!(r.sources.iter().all(|s| s.name != "DXVK-NVAPI"));
    assert_eq!(r.record.skipped.len(), 1);

    // An old Proton has one, but without the lines about driver settings.
    let old = support::tests::runner(crate::library::RunnerKind::ValveProton, "proton-9.0-4");
    assert!(!has_nvapi(&old));
    assert!(has_nvapi(&Runner::default()));
    // Only left out options are a run worth showing, too.
    let record = Record {
        root: game.root.clone(),
        runner: old,
        skipped: vec!["x".into()],
        ..Default::default()
    };
    let (_, set) = game.start(record);
    let r = game.report(0);
    assert!(set.is_empty() && r.checks.is_empty() && r.sources.is_empty());
}

#[test]
fn every_open_entry_says_why_and_what_helps() {
    use crate::library::RunnerKind;
    let game = Game::new();
    let mut seen = 0;
    for runner in [
        Runner::default(),
        Runner::native(),
        support::tests::runner(RunnerKind::GeProton, "GE-Proton11-20"),
        support::tests::runner(RunnerKind::ValveProton, "proton-9.0-4"),
    ] {
        for fg in 0..profile::FG.len() {
            for hdr in 0..profile::HDR.len() {
                for gamescope in [false, true] {
                    let p = profile::Profile {
                        fg,
                        hdr,
                        gamescope,
                        sr: 2,
                        fps: 60,
                        hud: true,
                        gamemode: true,
                        nvapi: true,
                        indicator: true,
                        reflex: true,
                        hags: true,
                        ser: true,
                        nvk: true,
                        log: true,
                        wayland: true,
                        streamline: true,
                        runtime: 1 + fg % 2,
                        sl_upgrade: fg < 6,
                        vfg_quality: 1,
                        contrast: 1,
                        middle_grey: 40,
                        sm86_toggle: gamescope,
                        lsfg_profile: if gamescope { "a".into() } else { String::new() },
                        ..Default::default()
                    };
                    let plan = p.plan_for(&runner).unwrap();
                    let record = Record {
                        root: game.root.clone(),
                        runner: runner.clone(),
                        requested: plan.env,
                        wrappers: plan.wrappers,
                        ..Default::default()
                    };
                    for c in compare::compare(&record, &[], &[]) {
                        seen += 1;
                        assert_eq!(c.state, State::NoEvidence);
                        assert!(
                            !c.reason.text.is_empty() && !c.reason.help.is_empty(),
                            "{c:?}"
                        );
                        // A name of its own for everything, not the variable.
                        assert!(!c.what.contains('_') && !c.wanted.contains('_'), "{c:?}");
                    }
                }
            }
        }
    }
    assert!(seen > 1000);
}

#[test]
fn layer_values_are_compared() {
    let game = Game::new();
    game.begin(&env(&[("NV_VFG_VK", "1"), ("NV_VFG_VK_QUALITY", "high")]));
    game.layer_log("nv-vfg-vk", &dated(VFG, 1));
    let r = game.report(0);
    assert_eq!(state(&r, "Video FG, Qualität"), State::Contradicted);
    assert!(reason(&r, "Video FG, Qualität").text.contains("Mittel"));
    game.begin(&env(&[
        ("NV_HDR_VK", "1"),
        ("NV_HDR_VK_CONTRAST", "0"),
        ("NV_HDR_VK_MIDDLE_GREY", "44"),
    ]));
    game.layer_log("nv-hdr-vk", &dated(HDR, 1));
    let r = game.report(0);
    assert_eq!(state(&r, "TrueHDR, Kontrast"), State::Confirmed);
    assert_eq!(state(&r, "TrueHDR, Mittelgrau"), State::Contradicted);
}

#[test]
fn old_runs_make_room() {
    let game = Game::new();
    let (first, _) = game.begin(&drs(SR));
    let big = fs::File::create(first.join("nvpresent.log")).unwrap();
    big.set_len(BUDGET + 1).unwrap();
    // The start itself never fails because of it, and the newest run is not touched.
    let (second, _) = game.begin(&drs(SR));
    assert!(!first.exists() && second.exists());
    let big = fs::File::create(second.join("nvapi64.log")).unwrap();
    big.set_len(BUDGET / 2).unwrap();
    let (third, _) = game.begin(&drs(SR));
    assert!(second.exists() && third.exists());
    // A folder without a record is a start that broke off.
    fs::create_dir(third.parent().unwrap().join("9999999999999-1-00")).unwrap();
    assert_eq!(game.report(0).total, 2);
}
#[test]
fn the_state_folder_of_a_flatpak_is_found_from_outside() {
    let t = tempfile::tempdir().unwrap();
    let state_home = |list: &'static [(&str, &str)]| {
        let record = Record {
            root: "/spiel".into(),
            requested: env(&[("PROTON_LOG", "1")]),
            ..Default::default()
        };
        let given = |key: &str| list.iter().find(|(n, _)| *n == key).map(|(_, v)| v.into());
        let (dir, _) = begin(t.path(), record, &[], &given).unwrap().unwrap();
        let record: Record = storage::load(&dir.join(RECORD)).unwrap();
        record.state_home.unwrap()
    };
    let inside = Path::new("/h/.var/app/com.valvesoftware.Steam/.local/state");
    assert_eq!(state_home(&[("HOME", "/h")]), Path::new("/h/.local/state"));
    assert_eq!(
        state_home(&[("HOME", "/h"), ("FLATPAK_ID", flatpak::ID)]),
        inside
    );
}
