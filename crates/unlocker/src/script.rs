//! Turns a plan into a POSIX shell script.

use crate::plan::{CommandLine, Plan, Privilege, Step};
use crate::text::{Label, Lang, Text};
use crate::upstream::PROOF;
use serde::{Deserialize, Serialize};

/// Part of a plan. A reboot lies between them, so each is its own script.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Phase {
    Apply,
    Verify,
    Undo,
}

/// Quotes one word for a POSIX shell. NUL bytes, which no argument can hold,
/// are dropped.
pub fn quote(word: &str) -> String {
    let word = word.replace('\0', "");
    let plain = !word.is_empty()
        && word
            .bytes()
            .all(|c| c.is_ascii_alphanumeric() || b"_@%+:,./-".contains(&c));
    if plain {
        word
    } else {
        format!("'{}'", word.replace('\'', r"'\''"))
    }
}

/// A bare reserved word in first place would be syntax, not a program.
fn quote_program(word: &str) -> String {
    let quoted = quote(word);
    let reserved = [
        "case", "do", "done", "elif", "else", "esac", "fi", "for", "if", "in", "then", "until",
        "while",
    ];
    if reserved.contains(&quoted.as_str()) {
        format!("'{quoted}'")
    } else {
        quoted
    }
}

fn comment(out: &mut String, text: &str) {
    for line in text.lines() {
        let line: String = line
            .chars()
            .map(|c| if c.is_control() { ' ' } else { c })
            .collect();
        out.push_str(format!("# {line}").trim_end());
        out.push('\n');
    }
}

/// The shell line of a step exactly as the script runs or prints it, with
/// `sudo` where the step needs it. `None` for steps without a command.
pub fn render_command(step: &Step) -> Option<String> {
    step.command
        .as_ref()
        .filter(|c| !c.argv.is_empty())
        .map(|c| command(c, step.privilege))
}

fn command(command: &CommandLine, privilege: Privilege) -> String {
    let mut words: Vec<_> = command.argv.iter().map(|w| quote(w)).collect();
    if let (Some(first), Some(word)) = (words.first_mut(), command.argv.first()) {
        *first = quote_program(word);
    }
    if privilege == Privilege::Root {
        words.insert(0, "sudo".into());
    }
    let mut line = words.join(" ");
    if let Some(stdin) = &command.stdin {
        line = format!("printf '%s' {} | {line}", quote(stdin));
    }
    if let Some(cwd) = &command.cwd {
        line = format!("(cd -- {} && {line})", quote(cwd));
    }
    line
}

fn step(out: &mut String, step: &Step, number: usize, phase: Phase, lang: Lang) {
    let line = render_command(step);
    // Printed, not only a comment: after an error the last heading tells which
    // step failed and what to do.
    let heading = format!("{number}. {}", step.text(lang));
    out.push_str(&format!("\nsay {}\n", quote(&heading)));
    if step.reboot || step.manual {
        // The script neither restarts the machine nor guesses that something
        // was done by hand.
        if let Some(line) = line {
            out.push_str(&format!("printf '%s\\n' {}\n", quote(&format!("  {line}"))));
        }
        if step.manual {
            let prompt = quote(&format!("{} ", Label::Continue.text(lang)));
            out.push_str(&format!("printf '%s' {prompt}\nread -r _\n"));
        }
    } else if let Some(line) = line {
        out.push_str(&line);
        // A search without a hit ends with an error, and all checks should run.
        if phase == Phase::Verify {
            out.push_str(" || :");
        }
        out.push('\n');
    }
}

/// Renders one phase. The script stops at the first failing command, waits at
/// manual steps and never restarts the machine itself.
pub fn render_script(plan: &Plan, phase: Phase, lang: Lang) -> String {
    let mut out = String::from("#!/bin/sh\n");
    comment(&mut out, &phase.text(lang));
    comment(&mut out, &plan.proof.text(lang));
    if let Some(upstream) = &plan.upstream {
        comment(
            &mut out,
            &format!("{} {} {}", upstream.url, upstream.version, upstream.commit),
        );
    }
    let source = plan.upstream.as_ref().map(|u| &u.url);
    for link in plan.links.iter().filter(|l| Some(*l) != source) {
        comment(&mut out, link);
    }
    if phase == Phase::Apply {
        if !plan.hurdles.is_empty() {
            comment(&mut out, &Label::Hurdles.text(lang));
            for hurdle in &plan.hurdles {
                comment(&mut out, &format!("- {}", hurdle.text(lang)));
            }
        }
        if !plan.cautions.is_empty() {
            comment(&mut out, &Label::Cautions.text(lang));
            for caution in &plan.cautions {
                let text = caution.kind.text(lang);
                comment(&mut out, &format!("- {text} {}", caution.url));
            }
        }
    }
    let steps = match phase {
        Phase::Apply => &plan.steps,
        Phase::Verify => &plan.verify,
        Phase::Undo => &plan.undo,
    };
    body(&mut out, steps, phase, lang);
    out
}

/// Renders steps without a plan around them, such as those of
/// [`crate::verify_steps`]. Same rules as [`render_script`].
pub fn render_steps(steps: &[Step], phase: Phase, lang: Lang) -> String {
    let mut out = String::from("#!/bin/sh\n");
    comment(&mut out, &phase.text(lang));
    comment(&mut out, &PROOF.text(lang));
    body(&mut out, steps, phase, lang);
    out
}

fn body(out: &mut String, steps: &[Step], phase: Phase, lang: Lang) {
    out.push_str("set -eu\nsay() { printf '\\n%s\\n' \"$1\"; }\n");
    out.push_str(&format!(
        "if [ \"$(id -u)\" -eq 0 ]; then\n  printf '%s\\n' {} >&2\n  exit 1\nfi\n",
        quote(&Label::NotAsRoot.text(lang))
    ));
    for (at, item) in steps.iter().enumerate() {
        step(out, item, at + 1, phase, lang);
    }
}
