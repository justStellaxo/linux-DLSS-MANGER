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
