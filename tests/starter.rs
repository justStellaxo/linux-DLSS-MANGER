use sha2::{Digest, Sha256};
use std::{fs, process::Command};
#[test]
fn starter_applies_profile_and_blocks_protected_game() {
    let dir = tempfile::tempdir().unwrap();
    let profile_dir = dir.path().join("dlss-manager/profiles");
    fs::create_dir_all(&profile_dir).unwrap();
    let game = dir.path().join("Demo 1");
    fs::create_dir(&game).unwrap();
    let id = format!("{:x}", Sha256::digest(game.as_os_str().as_encoded_bytes()));
    let book = serde_json::json!({"root":game,"profiles":{"Demo":{"fg":4,"multiplier":3}},"selected":"Demo"});
    fs::write(profile_dir.join(format!("{id}.json")), book.to_string()).unwrap();
    let run = || {
        Command::new(env!("CARGO_BIN_EXE_dlss-manager"))
            .env("XDG_DATA_HOME", dir.path())
            .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent")
            .args(["--run", &id, "/usr/bin/printenv", "NV_VFG_VK_MULTIPLIER"])
            .output()
            .unwrap()
    };
    let result = run();
    assert!(result.status.success());
    assert_eq!(result.stdout, b"3\n");
    fs::create_dir(game.join("EasyAntiCheat")).unwrap();
    let result = run();
    assert!(!result.status.success());
    assert!(result.stdout.is_empty());
}

#[test]
fn runner_keeps_unrelated_settings_and_arguments_literal() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("dlss-manager");
    let game = dir.path().join("Game");
    fs::create_dir_all(data.join("profiles")).unwrap();
    fs::create_dir(&game).unwrap();
    let id = format!("{:x}", Sha256::digest(game.as_os_str().as_encoded_bytes()));
    let book = serde_json::json!({
        "root":game,"profiles":{"Selected":{"sr":2,"mode":1,"fg":4,"hdr":2}},"selected":"Selected"
    });
    fs::write(data.join(format!("profiles/{id}.json")), book.to_string()).unwrap();
    let starter = || {
        let mut cmd = Command::new(env!("CARGO_BIN_EXE_dlss-manager"));
        cmd.env("XDG_DATA_HOME", dir.path())
            .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent")
            .env("VK_INSTANCE_LAYERS", "KEEP")
            .env("DXVK_NVAPI_DRS_SETTINGS", "EXISTING=1,NGX_DLSS_SR_MODE=4")
            .args(["--run", &id]);
        cmd
    };
    let env = starter()
        .args([
            "/usr/bin/printenv",
            "VK_INSTANCE_LAYERS",
            "DXVK_NVAPI_DRS_SETTINGS",
        ])
        .output()
        .unwrap();
    assert!(env.status.success());
    let text = String::from_utf8(env.stdout).unwrap();
    assert!(text.contains("VK_LAYER_NVHDRVK_sdr_to_hdr:KEEP"));
    assert!(text.contains("EXISTING=1"));
    assert!(text.contains("NGX_DLSS_SR_MODE=1"));
    assert!(!text.contains("NGX_DLSS_SR_MODE=4"));
    let echo = starter()
        .args(["/usr/bin/printf", "%s", "two words $HOME"])
        .output()
        .unwrap();
    assert_eq!(echo.stdout, b"two words $HOME");
}

#[test]
fn changed_dll_blocks_start() {
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("dlss-manager");
    let game = dir.path().join("Demo");
    fs::create_dir_all(data.join("profiles")).unwrap();
    fs::create_dir(&game).unwrap();
    let id = format!("{:x}", Sha256::digest(game.as_os_str().as_encoded_bytes()));
    let path = game.join("nvngx_dlss.dll");
    let book = serde_json::json!({"root":game,"profiles":{"Demo":{"dlls":{(path.to_str().unwrap()):"no-longer-installed"}}},"selected":"Demo"});
    fs::write(data.join(format!("profiles/{id}.json")), book.to_string()).unwrap();
    let run = Command::new(env!("CARGO_BIN_EXE_dlss-manager"))
        .env("XDG_DATA_HOME", dir.path())
        .env("DBUS_SESSION_BUS_ADDRESS", "unix:path=/nonexistent")
        .args(["--run", &id, "/usr/bin/printf", "started"])
        .output()
        .unwrap();
    assert!(!run.status.success());
    assert!(run.stdout.is_empty());
    assert!(String::from_utf8_lossy(&run.stderr).contains("DLL-Profil"));
}
