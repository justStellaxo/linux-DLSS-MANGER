//! Plans for the page and the command line, and what was started from the app.
use crate::storage;
use anyhow::{Context, Result};
use gpu_unlocker::text::Lang;
use gpu_unlocker::*;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

pub fn source_dir(root: &Path) -> String {
    root.join("quellen").to_string_lossy().into_owned()
}

fn request(
    report: &Report,
    target: &PlanTarget,
    action: Action,
    dir: &str,
) -> Result<Plan, PlanError> {
    let request = PlanRequest {
        action,
        target: target.clone(),
        source_dir: dir.into(),
    };
    plan(report, &request)
}

pub fn enable(
    report: &Report,
    target: &PlanTarget,
    trial: bool,
    dir: &str,
) -> Result<Plan, PlanError> {
    request(report, target, Action::Enable { trial }, dir)
}

pub fn disable(
    report: &Report,
    target: &PlanTarget,
    remove_packages: bool,
) -> Result<Plan, PlanError> {
    request(report, target, Action::Disable { remove_packages }, "")
}

pub fn verify_script(report: &Report, target: &PlanTarget) -> Result<String, PlanError> {
    let steps = verify_steps(report, target)?;
    Ok(render_steps(&steps, Phase::Verify, Lang::De))
}

/// The way back from the state found now; before a setup the way back that the
/// setup would need.
pub fn undo_script(
    report: &Report,
    target: &PlanTarget,
    trial: bool,
    dir: &str,
) -> Result<String, PlanError> {
    match disable(report, target, true) {
        Ok(plan) => Ok(render_script(&plan, Phase::Apply, Lang::De)),
        Err(PlanError::NothingToDo) => {
            let plan = enable(report, target, trial, dir)?;
            Ok(render_script(&plan, Phase::Undo, Lang::De))
        }
        Err(error) => Err(error),
    }
}

/// Whether something asks for the unlock or shows it, whatever the outcome.
fn switched_on(state: &State) -> bool {
    matches!(
        state,
        State::Requested
            | State::Reported
            | State::Measured { .. }
            | State::Failed { .. }
            | State::LostAfterResume
    )
}

/// Which of the two buttons make sense: set up, take back.
pub fn offers(report: &Report, target: &PlanTarget) -> (bool, bool) {
    let possible = |plan: Result<Plan, PlanError>| match plan {
        Ok(_) | Err(PlanError::Conflict { .. }) => true,
        Err(_) => false,
    };
    // Whether the source folder is usable is told when the plan is opened.
    let set_up = possible(enable(report, target, false, "/quellen"));
    let take_back = possible(disable(report, target, true));
    // Plans that only point to the project's documentation always exist.
    let on = match target {
        PlanTarget::P2p { a, b } => report.pair(a, b).map(|p| {
            let seen = matches!(
                p.state,
                P2pState::OfferedUnverified | P2pState::Verified { .. } | P2pState::DataMismatch
            );
            seen || p.routes.iter().any(|r| r.requested)
        }),
        PlanTarget::Unlock { pci, id } => match id {
            UnlockId::GpuUnlock | UnlockId::TuringUnlock => None,
            // On is what the firmware should do anyway, nothing to undo.
            UnlockId::ResizableBar => return (set_up, false),
            _ => report
                .card(pci)
                .and_then(|c| c.unlock(*id))
                .map(|u| switched_on(&u.state)),
        },
    };
    on.map_or((set_up, take_back), |on| (set_up && !on, take_back && on))
}

/// A script that was started and whose result still has to be checked.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Pending {
    pub title: String,
    pub target: PlanTarget,
    pub trial: bool,
    /// Boot in which the script was started.
    pub boot_id: Option<String>,
    pub verify: String,
    /// The way back from this setup, missing after taking one back.
    pub undo: Option<String>,
}

impl Pending {
    /// `None` if it cannot be told.
    pub fn restarted(&self, now: Option<&str>) -> Option<bool> {
        Some(self.boot_id.as_deref()? != now?)
    }
}

pub fn dir(root: &Path) -> PathBuf {
    root.join("unlocks")
}

pub fn pending_file(root: &Path) -> PathBuf {
    dir(root).join("offen.json")
}

pub fn load_pending(root: &Path) -> Result<Vec<Pending>> {
    storage::load_or_default(&pending_file(root))
        .context("Merkliste offener Prüfungen nicht lesbar")
}

/// Fails if the list on the disk is damaged. It may hold the way back of an earlier unlock.
pub fn save_pending(root: &Path, list: &[Pending]) -> Result<()> {
    load_pending(root)?;
    crate::terminal::private_dir(&dir(root))?;
    storage::save(&pending_file(root), &list)
}

#[cfg(test)]
#[path = "../crates/unlocker/tests/common/mod.rs"]
pub mod machine;

#[cfg(test)]
mod tests {
    use super::machine::*;
    use super::*;

    fn tensor() -> PlanTarget {
        PlanTarget::Unlock {
            pci: AMPERE.into(),
            id: UnlockId::GpuUnlock,
        }
    }

    fn installed() -> Machine {
        let mut m = Machine::example();
        m.load("gpu_unlock", AMPERE);
        m.write(
            &format!("lib/modules/{KERNEL}/updates/dkms/gpu_unlock.ko"),
            "",
        );
        m.write(
            "etc/default/grub.d/zz-gpu-unlock.cfg",
            format!("GRUB_CMDLINE_LINUX_DEFAULT=\"$GRUB_CMDLINE_LINUX_DEFAULT gpu_unlock.targets={AMPERE}\"\n"),
        );
        m.log(&["pci 0000:03:00.0: gpu_unlock: unlocked"]);
        m
    }

    #[test]
    fn buttons_follow_the_state() {
        let fresh = Machine::example().scan();
        let id = |pci: &str, id| PlanTarget::Unlock {
            pci: pci.into(),
            id,
        };
        assert_eq!(offers(&fresh, &tensor()), (true, false));
        assert_eq!(
            offers(&fresh, &id(AMPERE, UnlockId::ResizableBar)),
            (true, false)
        );
        assert_eq!(
            offers(&fresh, &id(BLACKWELL_1, UnlockId::ResizableBar)),
            (false, false)
        );
        assert_eq!(
            offers(&fresh, &id(BLACKWELL_1, UnlockId::GpuUnlock)),
            (false, false)
        );
        let pair = PlanTarget::P2p {
            a: BLACKWELL_1.into(),
            b: BLACKWELL_2.into(),
        };
        assert_eq!(offers(&fresh, &pair), (true, false));
        let done = installed().scan();
        assert_eq!(offers(&done, &tensor()), (false, true));
    }

    /// After a trial the option is gone from the next boot, so the permanent
    /// setup must still be on offer.
    #[test]
    fn trial_can_become_permanent() {
        let m = installed();
        m.remove("etc/default/grub.d/zz-gpu-unlock.cfg");
        assert_eq!(offers(&m.scan(), &tensor()), (true, true));
    }

    /// The boot after a trial: the module is there, nothing asks for it.
    #[test]
    fn finished_trial_can_be_removed() {
        let m = installed();
        m.remove("etc/default/grub.d/zz-gpu-unlock.cfg");
        m.remove("sys/module/gpu_unlock");
        m.write("proc/cmdline", "quiet");
        let report = m.scan();
        assert_eq!(offers(&report, &tensor()), (true, true));
        assert!(disable(&report, &tensor(), false).is_err());
        let script = undo_script(&report, &tensor(), true, "/quellen").unwrap();
        assert!(script.contains("sudo dpkg --remove gpu-unlock-dkms"));
    }

    #[test]
    fn checks_and_way_back_exist_before_and_after_the_setup() {
        for m in [Machine::example(), installed()] {
            let report = m.scan();
            let verify = verify_script(&report, &tensor()).unwrap();
            assert!(verify.contains("Xid"), "{verify}");
            assert!(verify.contains("Tensor-Durchsatz messen"));
            assert!(!verify.contains("\nsudo "));
        }
        let before = undo_script(&Machine::example().scan(), &tensor(), true, "/quellen").unwrap();
        assert!(before.contains("dpkg --remove"));
        let after = undo_script(&installed().scan(), &tensor(), false, "/quellen").unwrap();
        assert!(after.contains("rm -f /etc/default/grub.d/zz-gpu-unlock.cfg"));
        assert!(after.contains("dpkg --remove"));
    }

    #[test]
    fn pending_checks_survive_a_restart() {
        let t = tempfile::tempdir().unwrap();
        assert!(load_pending(t.path()).unwrap().is_empty());
        let entry = Pending {
            title: "Test".into(),
            target: tensor(),
            trial: true,
            boot_id: Some("a".into()),
            verify: "true".into(),
            undo: None,
        };
        save_pending(t.path(), std::slice::from_ref(&entry)).unwrap();
        assert_eq!(load_pending(t.path()).unwrap()[0], entry);
        assert_eq!(entry.restarted(Some("a")), Some(false));
        assert_eq!(entry.restarted(Some("b")), Some(true));
        assert_eq!(entry.restarted(None), None);
        let file = pending_file(t.path());
        std::fs::write(&file, b"[{\"title\"").unwrap();
        let e = save_pending(t.path(), &[entry]).unwrap_err();
        assert!(format!("{e:#}").contains("unvollständig"), "{e:#}");
        assert_eq!(std::fs::read(&file).unwrap(), b"[{\"title\"");
    }
}
