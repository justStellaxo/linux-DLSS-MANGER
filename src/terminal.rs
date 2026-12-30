//! Opens a script in the user's terminal. The script asks for the password
//! itself; this program stays an ordinary user process.
use anyhow::{Context, Result, bail};
use std::{
    ffi::OsStr,
    fs,
    io::Write,
    os::unix::{
        fs::{DirBuilderExt, PermissionsExt},
        process::CommandExt,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

/// Program and what has to stand before the command, read from the manual pages
/// and, for kgx, from its source. All of them take the command as separate words.
const TERMINALS: [(&str, &[&str]); 11] = [
    ("xdg-terminal-exec", &[]),
    ("x-terminal-emulator", &["-e"]),
    ("ptyxis", &["--"]),
    ("kgx", &["--"]),
    ("gnome-terminal", &["--"]),
    ("konsole", &["-e"]),
    ("kitty", &[]),
    ("alacritty", &["-e"]),
    ("foot", &[]),
    ("xfce4-terminal", &["-x"]),
    ("xterm", &["-e"]),
];

pub fn find(path: &OsStr) -> Option<(PathBuf, &'static [&'static str])> {
    TERMINALS.iter().find_map(|(name, before)| {
        std::env::split_paths(path)
            .filter(|dir| dir.is_absolute())
            .map(|dir| dir.join(name))
            .find(|p| {
                fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
            })
            .map(|program| (program, *before))
    })
}

/// A folder that only the user can enter.
pub fn private_dir(dir: &Path) -> Result<()> {
    let result = fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(dir)
        .and_then(|()| fs::symlink_metadata(dir))
        .with_context(|| format!("Ordner {}", dir.display()))?;
    if !result.is_dir() {
        bail!("{} ist kein eigener Ordner", dir.display());
    }
    fs::set_permissions(dir, fs::Permissions::from_mode(0o700))?;
    Ok(())
}

/// Replaces the file instead of writing into it: a shell may still be reading
/// the previous script.
fn write(path: &Path, text: &str) -> Result<()> {
    let dir = path.parent().context("Kein Zielordner")?;
    let mut file = tempfile::NamedTempFile::new_in(dir)?;
    file.write_all(text.as_bytes())?;
    file.as_file().sync_all()?;
    file.persist(path)?;
    Ok(())
}

/// Runs the script and keeps the window open. The trap keeps this shell alive
/// when Ctrl+C ends the script.
fn wrapper(script: &Path) -> Result<String> {
    let script = script.to_str().context("Der Ordnername ist kein UTF-8")?;
    Ok(format!(
        "#!/bin/sh
trap : INT
sh {}
code=$?
if [ \"$code\" -eq 0 ]; then
  printf '\\n%s\\n' 'Das Skript ist bis zum Ende gelaufen.'
else
  printf '\\n%s\\n' \"Das Skript wurde vorzeitig beendet (Code $code). Die letzte Überschrift zeigt den Schritt.\"
fi
printf '%s' 'Zum Schließen Enter drücken: '
read -r _
",
        gpu_unlocker::quote(script)
    ))
}

/// Writes `script` below `dir` and opens a terminal with it. Returns the name of
/// the terminal.
pub fn open(dir: &Path, name: &str, script: &str, path: &OsStr) -> Result<String> {
    let (program, before) = find(path).context(
        "Kein bekanntes Terminal gefunden. Das Skript kopieren oder speichern und selbst starten.",
    )?;
    private_dir(dir)?;
    let file = dir.join(format!("{name}.sh"));
    write(&file, script)?;
    let start = dir.join(format!("{name}-fenster.sh"));
    write(&start, &wrapper(&file)?)?;
    let title = program
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    let mut command = Command::new(&program);
    command
        .args(before)
        .arg("/bin/sh")
        .arg(&start)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0);
    if let Some(dirs) = directories::BaseDirs::new() {
        command.current_dir(dirs.home_dir());
    }
    let mut child = command
        .spawn()
        .with_context(|| format!("{title} startet nicht"))?;
    let deadline = Instant::now() + Duration::from_millis(1500);
    while Instant::now() < deadline {
        match child.try_wait()? {
            Some(status) if status.success() => return Ok(title),
            Some(status) => bail!(
                "{title} wurde sofort beendet ({status}). Falls kein Fenster offen ist, das Skript kopieren oder speichern."
            ),
            None => std::thread::sleep(Duration::from_millis(50)),
        }
    }
    std::thread::spawn(move || child.wait());
    Ok(title)
}

#[cfg(test)]
pub mod tests {
    use super::*;

    /// Notes its arguments and runs the command like a terminal would.
    pub fn stand_in(bin: &Path, name: &str, skip: usize) {
        fs::create_dir_all(bin).unwrap();
        let file = bin.join(name);
        let text = format!(
            "#!/bin/sh\nprintf '%s\\n' \"$@\" >\"$0.args\"\nshift {skip}\necho | \"$@\" >\"$0.tmp\" 2>&1\nmv \"$0.tmp\" \"$0.out\"\n"
        );
        fs::write(&file, text).unwrap();
        fs::set_permissions(&file, fs::Permissions::from_mode(0o755)).unwrap();
    }

    pub fn wait_for(path: &Path) -> String {
        for _ in 0..200 {
            if let Ok(text) = fs::read_to_string(path) {
                return text;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        panic!("{} fehlt", path.display());
    }

    #[test]
    fn every_terminal_gets_the_script_as_separate_words() {
        for (name, before) in TERMINALS {
            let t = tempfile::tempdir().unwrap();
            let bin = t.path().join("bin");
            stand_in(&bin, name, before.len());
            // With a space and a quote, as in unusual home directories.
            let dir = t.path().join("Daten von O'Hara/unlocks");
            let title = open(&dir, "test", "echo erledigt; exit 3", bin.as_os_str()).unwrap();
            assert_eq!(title, name);
            let out = wait_for(&bin.join(format!("{name}.out")));
            assert!(out.contains("erledigt\n"), "{name}: {out}");
            assert!(out.contains("Code 3") && out.contains("Enter"), "{out}");
            let start = dir.join("test-fenster.sh");
            let mut expected: Vec<_> = before.iter().map(|s| s.to_string()).collect();
            expected.extend(["/bin/sh".into(), start.display().to_string()]);
            let args = fs::read_to_string(bin.join(format!("{name}.args"))).unwrap();
            assert_eq!(args.lines().collect::<Vec<_>>(), expected);
            let mode = |p: &Path| fs::metadata(p).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode(&dir), 0o700);
            assert_eq!(mode(&dir.join("test.sh")), 0o600);
        }
    }

    #[test]
    fn reports_missing_and_failing_terminals() {
        let t = tempfile::tempdir().unwrap();
        let dir = t.path().join("unlocks");
        let error = open(&dir, "test", "", t.path().as_os_str()).unwrap_err();
        assert!(error.to_string().contains("Kein bekanntes Terminal"));
        assert!(!dir.exists());
        let xterm = t.path().join("xterm");
        fs::write(&xterm, "#!/bin/sh\nexit 1\n").unwrap();
        assert!(find(t.path().as_os_str()).is_none(), "not executable");
        fs::set_permissions(&xterm, fs::Permissions::from_mode(0o755)).unwrap();
        let error = open(&dir, "test", "", t.path().as_os_str()).unwrap_err();
        assert!(error.to_string().contains("sofort beendet"));
    }

    #[test]
    fn refuses_a_linked_folder_and_tightens_an_open_one() {
        let t = tempfile::tempdir().unwrap();
        let real = t.path().join("real");
        fs::create_dir(&real).unwrap();
        fs::set_permissions(&real, fs::Permissions::from_mode(0o755)).unwrap();
        let link = t.path().join("link");
        std::os::unix::fs::symlink(&real, &link).unwrap();
        assert!(private_dir(&link).is_err());
        private_dir(&real).unwrap();
        assert_eq!(
            fs::metadata(&real).unwrap().permissions().mode() & 0o777,
            0o700
        );
    }
}
