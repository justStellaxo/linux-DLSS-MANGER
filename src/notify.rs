//! Desktop notification through installed tools. Used by the launcher, which has no window.
use std::{
    process::{Command, Stdio},
    time::{Duration, Instant},
};

fn literal(text: &str) -> String {
    let mut out = String::from("\"");
    for c in text.chars() {
        match c {
            '"' | '\\' => out.extend(['\\', c]),
            '\n' => out.push_str("\\n"),
            c => out.push(c),
        }
    }
    out + "\""
}
fn commands(title: &str, body: &str) -> [(&'static str, Vec<String>); 2] {
    // Notification servers read the body as markup.
    let body = body
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;");
    let send = [
        "--app-name=DLSS Manager",
        "--icon=dlss-manager",
        "--",
        title,
        &body,
    ];
    let call = [
        "call",
        "--session",
        "--dest=org.freedesktop.Notifications",
        "--object-path=/org/freedesktop/Notifications",
        "--method=org.freedesktop.Notifications.Notify",
        "\"DLSS Manager\"",
        "0",
        "\"dlss-manager\"",
        &literal(title),
        &literal(&body),
        "[]",
        "{}",
        "15000",
    ];
    [
        ("notify-send", send.map(String::from).into()),
        ("gdbus", call.map(String::from).into()),
    ]
}
/// Returns whether a tool accepted the message. Never waits longer than a few seconds.
pub fn send(title: &str, body: &str) -> bool {
    commands(title, body)
        .into_iter()
        .any(|(tool, args)| run(tool, &args))
}
fn run(tool: &str, args: &[String]) -> bool {
    let Ok(mut child) = Command::new(tool)
        .args(args)
        // Steam points these at its own runtime, which breaks system programs.
        .env_remove("LD_PRELOAD")
        .env_remove("LD_LIBRARY_PATH")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
    else {
        return false;
    };
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return status.success(),
            Ok(None) if start.elapsed() < Duration::from_secs(2) => {
                std::thread::sleep(Duration::from_millis(20))
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return false;
            }
        }
    }
}
#[test]
fn quotes_text_for_gdbus() {
    let [send, call] = commands("T", "a \"b\" <c>\n\\d");
    assert_eq!(send.1.last().unwrap(), "a \"b\" &lt;c&gt;\n\\d");
    assert_eq!(call.1[9], "\"a \\\"b\\\" &lt;c&gt;\\n\\\\d\"");
}
