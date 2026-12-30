//! Installation and rollback as data. Nothing here runs a command.

use crate::pci::normalize_pci;
use crate::report::*;
use crate::targets::{self, Targets};
use crate::upstream::*;
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct PlanRequest {
    pub action: Action,
    pub target: PlanTarget,
    /// Absolute directory for upstream sources. Only used when a kernel module
    /// has to be built; must not contain spaces, upstream's Makefile breaks on them.
    pub source_dir: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum Action {
    /// `trial` leaves the boot configuration alone: the user types the option
    /// once into the boot menu. Recommended for the first attempt.
    Enable {
        trial: bool,
    },
    Disable {
        remove_packages: bool,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlanTarget {
    Unlock { pci: String, id: UnlockId },
    P2p { a: String, b: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Plan {
    pub schema: u32,
    pub request: PlanRequest,
    /// How well the commands are proven. Show this to the user.
    pub proof: Proof,
    pub upstream: Option<Upstream>,
    pub links: Vec<String>,
    /// Cards named on the kernel command line after the plan.
    pub targets: Vec<String>,
    /// Configured entries that never had an effect and are left out.
    pub dropped_targets: Vec<String>,
    pub hurdles: Vec<Hurdle>,
    pub cautions: Vec<Caution>,
    pub steps: Vec<Step>,
    /// To run after the last reboot.
    pub verify: Vec<Step>,
    /// The way back to the state before the plan.
    pub undo: Vec<Step>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Step {
    pub kind: StepKind,
    /// Missing if there is only something to do by hand.
    pub command: Option<CommandLine>,
    pub privilege: Privilege,
    pub manual: bool,
    /// The machine restarts in this step.
    pub reboot: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CommandLine {
    pub argv: Vec<String>,
    pub stdin: Option<String>,
    pub cwd: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Privilege {
    User,
    /// Must run as root; `argv` does not contain `sudo`.
    Root,
    /// Start as a normal user, the command calls `sudo` where needed.
    AsksItself,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StepKind {
    InstallBuildTools,
    InstallKernelHeaders,
    EnrollSigningKey,
    CreateSourceDir,
    FetchSource,
    CheckoutPinnedCommit,
    FetchInputs,
    /// Files with a wrong sum stay in `dir` and upstream does not replace them.
    CheckInputs {
        dir: String,
    },
    BuildAndInstall,
    BuildByHand {
        url: String,
    },
    CheckModuleBuilt,
    CreateBootDirectory,
    WriteBootFile {
        path: String,
    },
    DeleteBootFile {
        path: String,
    },
    UpdateBootLoader,
    SetKernelOption {
        option: String,
    },
    RemoveKernelOption {
        option: String,
    },
    SetKernelOptionByHand {
        option: String,
    },
    RemoveKernelOptionByHand {
        option: String,
        path: Option<String>,
    },
    Reboot,
    RebootOnceWithOption {
        option: String,
    },
    RemovePackages,
    RecoverInBootMenu {
        option: String,
    },
    PowerOffFully,
    CheckKernelLog,
    CheckBoundDriver {
        pci: String,
    },
    CheckAllCards,
    CheckGpuErrors,
    ScanAgain,
    MeasureTensorRate,
    EnableBarInFirmware,
    DisableBarInFirmware,
    CheckBarSize {
        pci: String,
    },
    InstallDriverVersion {
        version: String,
    },
    BuildPatchedModules {
        url: String,
    },
    RestoreStockModules,
    PatchLibcuda {
        url: String,
    },
    RestoreLibcuda,
    CheckP2pMatrix,
    CheckP2pData,
    FollowProjectDocs {
        url: String,
    },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum PlanError {
    UnknownCard,
    UnknownPair,
    /// The card has no entry for this unlock at all.
    UnknownUnlock,
    NotAvailable {
        reason: NoReason,
    },
    /// Disable the other unlock for this card first.
    Conflict {
        other: UnlockId,
    },
    NothingToDo,
    BadSourceDir,
}

impl std::fmt::Display for PlanError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&crate::text::Text::text(self, crate::text::Lang::En))
    }
}

impl std::error::Error for PlanError {}

fn run<S: AsRef<str>>(kind: StepKind, privilege: Privilege, argv: &[S]) -> Step {
    Step {
        kind,
        command: Some(CommandLine {
            argv: argv.iter().map(|s| s.as_ref().to_owned()).collect(),
            stdin: None,
            cwd: None,
        }),
        privilege,
        manual: false,
        reboot: false,
    }
}

fn by_hand(kind: StepKind) -> Step {
    Step {
        kind,
        command: None,
        privilege: Privilege::User,
        manual: true,
        reboot: false,
    }
}

impl Step {
    fn cwd(mut self, dir: &str) -> Self {
        if let Some(command) = &mut self.command {
            command.cwd = Some(dir.into());
        }
        self
    }

    fn stdin(mut self, text: String) -> Self {
        if let Some(command) = &mut self.command {
            command.stdin = Some(text);
        }
        self
    }

    fn reboots(mut self) -> Self {
        self.reboot = true;
        self
    }
}

fn reboot() -> Step {
    run(StepKind::Reboot, Privilege::Root, &["systemctl", "reboot"]).reboots()
}

/// Describes how to switch an unlock on or off. Hurdles in the result are not
/// an error: some of them the plan removes itself, the others the user has to
/// clear first.
pub fn plan(report: &Report, request: &PlanRequest) -> Result<Plan, PlanError> {
    let mut plan = Plan {
        schema: SCHEMA,
        request: request.clone(),
        proof: PROOF,
        upstream: None,
        links: Vec::new(),
        targets: Vec::new(),
        dropped_targets: Vec::new(),
        hurdles: Vec::new(),
        cautions: Vec::new(),
        steps: Vec::new(),
        verify: Vec::new(),
        undo: Vec::new(),
    };
    match &request.target {
        PlanTarget::Unlock { pci, id } => {
            let card = report.card(pci).ok_or(PlanError::UnknownCard)?;
            let unlock = card.unlock(*id).ok_or(PlanError::UnknownUnlock)?;
            plan.hurdles = unlock.hurdles.clone();
            plan.cautions = unlock.cautions.clone();
            if matches!(request.action, Action::Enable { .. })
                && let Availability::No { reason } = unlock.availability
            {
                return Err(PlanError::NotAvailable { reason });
            }
            if let Some(unlocker) = Unlocker::from_id(*id) {
                Module { report, unlocker }.fill(&mut plan, card)?;
            } else if *id == UnlockId::ResizableBar {
                resizable_bar(&mut plan, card, unlock)?;
            } else {
                nvdriver(&mut plan);
            }
        }
        PlanTarget::P2p { a, b } => {
            let pair = report.pair(a, b).ok_or(PlanError::UnknownPair)?;
            p2p(&mut plan, report, pair)?;
        }
    }
    Ok(plan)
}

/// The checks for an unlock that was set up, whatever the scan says about it.
/// [`plan`] has the same ones, but refuses when there is nothing left to do.
pub fn verify_steps(report: &Report, target: &PlanTarget) -> Result<Vec<Step>, PlanError> {
    let refuse = |availability: &Availability| match availability {
        Availability::No { reason } => Err(PlanError::NotAvailable { reason: *reason }),
        _ => Ok(()),
    };
    match target {
        PlanTarget::Unlock { pci, id } => {
            let card = report.card(pci).ok_or(PlanError::UnknownCard)?;
            let unlock = card.unlock(*id).ok_or(PlanError::UnknownUnlock)?;
            refuse(&unlock.availability)?;
            if let Some(unlocker) = Unlocker::from_id(*id) {
                Ok(Module { report, unlocker }.checks(card, true))
            } else if *id == UnlockId::ResizableBar {
                bar_checks(card)
            } else {
                Ok(vec![by_hand(StepKind::ScanAgain)])
            }
        }
        PlanTarget::P2p { a, b } => {
            let pair = report.pair(a, b).ok_or(PlanError::UnknownPair)?;
            let route = |id| pair.routes.iter().find(|r| r.id == id);
            if route(P2pRouteId::Nvdriver).is_some_and(|r| r.availability.is_yes()) {
                return Ok(nvdriver_p2p_checks());
            }
            let route = route(P2pRouteId::PatchedOpenModules).ok_or(PlanError::UnknownUnlock)?;
            refuse(&route.availability)?;
            p2p_checks(report, pair, true)
        }
    }
}

fn nvdriver_p2p_checks() -> Vec<Step> {
    [StepKind::ScanAgain, StepKind::CheckP2pData]
        .map(by_hand)
        .to_vec()
}

/// Plans for gpu_unlock and turing_unlock.
struct Module<'a> {
    report: &'a Report,
    unlocker: Unlocker,
}

impl Module<'_> {
    /// Read after every other file in the directory, so that this value ends up
    /// last on the command line. The last one wins.
    fn drop_in(&self) -> String {
        format!("/etc/default/grub.d/zz-{}.cfg", self.unlocker.project())
    }

    fn option(&self, targets: &[String]) -> String {
        format!("{}={}", self.unlocker.option(), targets.join(","))
    }

    fn settings(&self) -> impl DoubleEndedIterator<Item = &TargetSetting> {
        self.report
            .host
            .targets
            .iter()
            .filter(|s| s.unlocker == self.unlocker)
    }

    /// The setting the plan builds on. With a drop-in the files are decisive:
    /// the command line may come from a single edited boot.
    fn current(&self) -> Option<&TargetSetting> {
        let file = |s: &&TargetSetting| matches!(s.place, TargetPlace::File { .. });
        if self.report.host.boot_method == BootMethod::GrubDropIn {
            self.settings().rfind(file)
        } else {
            self.settings()
                .find(|s| !file(s))
                .or_else(|| self.settings().rfind(file))
        }
    }

    /// Explicit addresses, `all` spelled out, and entries without effect.
    fn addresses(&self, setting: Option<&TargetSetting>) -> (Vec<String>, Vec<String>) {
        match setting.map(|s| targets::parse(&s.value)) {
            None | Some(Targets::None) => Default::default(),
            Some(Targets::List { valid, invalid }) => (valid, invalid),
            Some(Targets::All) => {
                let cards = self.report.cards.iter();
                let all = cards
                    .filter(|c| c.vendor == crate::pci::NVIDIA && self.unlocker.supports(c.device));
                (
                    all.filter_map(|c| normalize_pci(&c.pci)).collect(),
                    Vec::new(),
                )
            }
        }
    }

    fn named_anywhere(&self, unlocker: Unlocker, card: &Card) -> bool {
        self.report.host.targets.iter().any(|s| {
            s.unlocker == unlocker
                && targets::parse(&s.value).names(unlocker, &card.pci, card.device)
        })
    }

    fn fill(&self, plan: &mut Plan, card: &Card) -> Result<(), PlanError> {
        let host = &self.report.host;
        let built = host
            .modules
            .iter()
            .any(|m| m.name == self.unlocker.module() && (m.loaded || m.built));
        let (mut targets, dropped) = self.addresses(self.current());
        let before = targets.clone();
        let upstream = self.unlocker.upstream();
        plan.links.push(upstream.url.clone());
        plan.dropped_targets = dropped;
        match plan.request.action {
            Action::Enable { trial } => {
                let other = Unlocker::ALL
                    .into_iter()
                    .find(|u| *u != self.unlocker && self.named_anywhere(*u, card));
                if let Some(other) = other {
                    return Err(PlanError::Conflict { other: other.id() });
                }
                let known = targets.contains(&card.pci);
                if known && built && host.boot_method == BootMethod::GrubDropIn {
                    return Err(PlanError::NothingToDo);
                }
                if !known {
                    targets.push(card.pci.clone());
                    targets.sort();
                }
                if !built {
                    self.install(plan, &upstream)?;
                }
                if trial {
                    let kind = StepKind::RebootOnceWithOption {
                        option: self.option(&targets),
                    };
                    plan.steps.push(by_hand(kind).reboots());
                } else {
                    plan.steps.extend(self.set(&targets));
                    plan.steps.push(reboot());
                }
                plan.verify = self.checks(card, true);
                plan.undo.push(by_hand(StepKind::RecoverInBootMenu {
                    option: self.unlocker.option().into(),
                }));
                if !trial {
                    plan.undo.extend(self.restore());
                }
                if !built && before.is_empty() {
                    plan.undo.extend(self.remove_packages());
                }
                plan.undo.push(reboot());
                plan.undo.push(by_hand(StepKind::PowerOffFully));
            }
            Action::Disable { remove_packages } => {
                // DKMS sources count as well: they build the module again.
                let installed = built
                    || card
                        .unlock(self.unlocker.id())
                        .is_some_and(|u| u.state == State::InstalledNotRequested);
                if !self.named_anywhere(self.unlocker, card) {
                    if remove_packages && installed {
                        return self.uninstall(plan, card);
                    }
                    return Err(PlanError::NothingToDo);
                }
                targets.retain(|t| *t != card.pci);
                if targets.is_empty() {
                    plan.steps.extend(self.clear());
                } else {
                    plan.steps.extend(self.set(&targets));
                }
                if remove_packages && targets.is_empty() && installed {
                    plan.steps.extend(self.remove_packages());
                }
                plan.steps.push(reboot());
                plan.verify = self.checks(card, false);
                plan.undo = self.restore();
                plan.undo.push(reboot());
            }
        }
        if targets.len() > 1
            && self.unlocker == Unlocker::GpuUnlock
            && matches!(plan.request.action, Action::Enable { .. })
            && !plan
                .cautions
                .iter()
                .any(|c| c.kind == CautionKind::HardRebootWithTwoCards)
        {
            plan.cautions
                .push(CautionKind::HardRebootWithTwoCards.into());
        }
        plan.targets = targets;
        plan.upstream = Some(upstream);
        Ok(())
    }

    /// For a module that is installed and that no setting asks for, as after a
    /// finished trial. There is no way back other than a new setup.
    fn uninstall(&self, plan: &mut Plan, card: &Card) -> Result<(), PlanError> {
        let wanted = self.settings().any(|s| match targets::parse(&s.value) {
            Targets::None => false,
            Targets::All => true,
            Targets::List { valid, .. } => !valid.is_empty(),
        });
        let remove = self.remove_packages().filter(|_| !wanted);
        let Some(remove) = remove else {
            return Err(PlanError::NothingToDo);
        };
        // What is left names no card, but would stay as an unknown option.
        if self.settings().next().is_some() {
            plan.steps.extend(self.clear());
        }
        plan.steps.push(remove);
        plan.steps.push(reboot());
        plan.verify = self.checks(card, false);
        plan.upstream = Some(self.unlocker.upstream());
        Ok(())
    }

    fn install(&self, plan: &mut Plan, upstream: &Upstream) -> Result<(), PlanError> {
        let host = &self.report.host;
        let family = if host.distribution.image_based {
            Family::Other
        } else {
            host.distribution.family
        };
        let base = plan.request.source_dir.trim_end_matches('/').to_owned();
        if !usable_source_dir(&base) {
            return Err(PlanError::BadSourceDir);
        }
        let short = upstream.commit.get(..7).unwrap_or(&upstream.commit);
        let dir = format!("{base}/{}-{short}", upstream.name);
        let steps = &mut plan.steps;
        let user = Privilege::User;
        if self.unlocker == Unlocker::TuringUnlock {
            // First, so that nothing is installed for a build that cannot work.
            steps.push(by_hand(StepKind::FollowProjectDocs {
                url: TURING_INPUTS_URL.into(),
            }));
        }
        if let Some(argv) = build_tools(family, &host.kernel) {
            steps.push(run(StepKind::InstallBuildTools, Privilege::Root, &argv));
        }
        if !host.kernel_headers && !matches!(family, Family::Debian | Family::Fedora) {
            steps.push(by_hand(StepKind::InstallKernelHeaders));
        }
        if host.secure_boot == SecureBoot::On {
            steps.push(by_hand(StepKind::EnrollSigningKey));
        }
        // Not `git clone`, which refuses a second run in the same directory. The
        // whole history, because makepkg clones this repository again.
        steps.push(run(StepKind::CreateSourceDir, user, &["git", "init", &dir]));
        let fetch = ["git", "fetch", &upstream.url, &upstream.commit];
        steps.push(run(StepKind::FetchSource, user, &fetch).cwd(&dir));
        // A branch, not a detached commit: makepkg clones the checkout and
        // builds from its default branch. Forced, so that remains of an aborted
        // run do not get in the way.
        let checkout = ["git", "checkout", "-f", "-B", "pinned", &upstream.commit];
        steps.push(run(StepKind::CheckoutPinnedCommit, user, &checkout).cwd(&dir));
        let Some(target) = install_target(family) else {
            steps.push(by_hand(StepKind::BuildByHand {
                url: upstream.url.clone(),
            }));
            return Ok(());
        };
        let mut build = vec!["make".to_owned(), target.to_owned()];
        if self.unlocker == Unlocker::GpuUnlock && family == Family::Debian {
            // Upstream's downloader keeps files that are already there, so they
            // can be checked between download and build. Outside the checkout,
            // because upstream packs the whole working tree.
            let inputs = format!("{base}/{}-{short}-inputs", upstream.name);
            let variable = format!("INPUTS={inputs}");
            steps.push(run(StepKind::FetchInputs, user, &["make", "inputs", &variable]).cwd(&dir));
            steps.push(
                run(
                    StepKind::CheckInputs {
                        dir: inputs.clone(),
                    },
                    user,
                    &["sha256sum", "-c", "-"],
                )
                .cwd(&inputs)
                .stdin(GPU_UNLOCK_INPUT_SUMS.into()),
            );
            build.push(variable);
        }
        steps.push(run(StepKind::BuildAndInstall, Privilege::AsksItself, &build).cwd(&dir));
        plan.proof = self.unlocker.proof(family);
        let check = ["modinfo", "-F", "version", self.unlocker.module()];
        steps.push(run(StepKind::CheckModuleBuilt, user, &check));
        Ok(())
    }

    fn write_drop_in(&self, value: &str) -> Vec<Step> {
        let path = self.drop_in();
        // Only the default entries get the option, so the recovery entry of the
        // boot menu stays free of it.
        let text = format!(
            "# {}: cards to unlock. Delete this file and run update-grub to undo.\n\
             GRUB_CMDLINE_LINUX_DEFAULT=\"$GRUB_CMDLINE_LINUX_DEFAULT {}={value}\"\n",
            self.unlocker.project(),
            self.unlocker.option(),
        );
        vec![
            run(
                StepKind::CreateBootDirectory,
                Privilege::Root,
                &["mkdir", "-p", "/etc/default/grub.d"],
            ),
            run(
                StepKind::WriteBootFile { path: path.clone() },
                Privilege::Root,
                &["tee", &path],
            )
            .stdin(text),
            update_grub(),
        ]
    }

    fn set(&self, targets: &[String]) -> Vec<Step> {
        self.set_value(&targets.join(","))
    }

    fn set_value(&self, value: &str) -> Vec<Step> {
        let option = format!("{}={value}", self.unlocker.option());
        match self.report.host.boot_method {
            BootMethod::GrubDropIn => self.write_drop_in(value),
            BootMethod::Grubby => {
                let argument = format!("--args={option}");
                vec![run(
                    StepKind::SetKernelOption { option },
                    Privilege::Root,
                    &["grubby", "--update-kernel=ALL", &argument],
                )]
            }
            BootMethod::Manual => vec![by_hand(StepKind::SetKernelOptionByHand { option })],
        }
    }

    fn delete_drop_in(&self) -> Step {
        let path = self.drop_in();
        run(
            StepKind::DeleteBootFile { path: path.clone() },
            Privilege::Root,
            &["rm", "-f", &path],
        )
    }

    /// Removes the option wherever it is set.
    fn clear(&self) -> Vec<Step> {
        let option = self.unlocker.option().to_owned();
        let by_hand = |path| {
            by_hand(StepKind::RemoveKernelOptionByHand {
                option: option.clone(),
                path,
            })
        };
        match self.report.host.boot_method {
            BootMethod::GrubDropIn => {
                let own = self.drop_in();
                let mut paths: Vec<_> = self
                    .settings()
                    .filter_map(|s| match &s.place {
                        TargetPlace::File { path } => Some(path.clone()),
                        _ => None,
                    })
                    .collect();
                paths.dedup();
                let known = !paths.is_empty();
                let has_own = paths.contains(&own);
                let mut steps: Vec<_> = paths
                    .into_iter()
                    .filter(|p| *p != own)
                    .map(|p| by_hand(Some(p)))
                    .collect();
                if has_own {
                    steps.push(self.delete_drop_in());
                }
                if known {
                    steps.push(update_grub());
                } else {
                    // Set in a place this crate does not know, or for one boot only.
                    steps.push(by_hand(None));
                }
                steps
            }
            BootMethod::Grubby => {
                let argument = format!("--remove-args={option}");
                vec![run(
                    StepKind::RemoveKernelOption {
                        option: option.clone(),
                    },
                    Privilege::Root,
                    &["grubby", "--update-kernel=ALL", &argument],
                )]
            }
            BootMethod::Manual => vec![by_hand(None)],
        }
    }

    /// Back to the configuration found by the scan.
    fn restore(&self) -> Vec<Step> {
        let own = self.drop_in();
        let previous = match self.report.host.boot_method {
            BootMethod::GrubDropIn => self
                .settings()
                .rfind(|s| matches!(&s.place, TargetPlace::File { path } if *path == own)),
            _ => self.current(),
        };
        // Written to a file that a root shell reads: only checked values.
        let value = match previous.map(|s| targets::parse(&s.value)) {
            Some(Targets::All) => Some("all".to_owned()),
            Some(Targets::List { valid, .. }) if !valid.is_empty() => Some(valid.join(",")),
            _ => None,
        };
        match (value, self.report.host.boot_method) {
            (Some(value), _) => self.set_value(&value),
            (None, BootMethod::GrubDropIn) => vec![self.delete_drop_in(), update_grub()],
            (None, _) => self.clear(),
        }
    }

    fn remove_packages(&self) -> Option<Step> {
        let distribution = &self.report.host.distribution;
        if distribution.image_based {
            return None;
        }
        let argv = remove_packages(distribution.family, self.unlocker)?;
        Some(run(StepKind::RemovePackages, Privilege::Root, &argv))
    }

    fn checks(&self, card: &Card, enabled: bool) -> Vec<Step> {
        let user = Privilege::User;
        let log = |pattern: &str| {
            ["journalctl", "-k", "-b", "--no-pager", "-g", pattern].map(String::from)
        };
        let bound = StepKind::CheckBoundDriver {
            pci: card.pci.clone(),
        };
        let mut steps = vec![
            run(StepKind::CheckKernelLog, user, &log(self.unlocker.module())),
            run(bound, user, &["lspci", "-nnk", "-s", &card.pci]),
            run(StepKind::CheckAllCards, user, &["nvidia-smi", "-L"]),
        ];
        if enabled {
            let errors = log("NVRM: Xid|RmInitAdapter");
            steps.push(run(StepKind::CheckGpuErrors, user, &errors));
        }
        steps.push(by_hand(StepKind::ScanAgain));
        if enabled {
            steps.push(by_hand(StepKind::MeasureTensorRate));
        }
        steps
    }
}

fn update_grub() -> Step {
    run(
        StepKind::UpdateBootLoader,
        Privilege::Root,
        &["update-grub"],
    )
}

fn usable_source_dir(dir: &str) -> bool {
    dir.starts_with('/')
        && dir.len() > 1
        && dir.split('/').all(|part| part != "..")
        && dir
            .chars()
            .all(|c| c.is_alphanumeric() || "/._+-@".contains(c))
}

fn bar_check(pci: &str) -> Step {
    let file = format!("/sys/bus/pci/devices/{pci}/resource");
    let kind = StepKind::CheckBarSize { pci: pci.into() };
    run(kind, Privilege::User, &["cat", &file])
}

fn bar_checks(card: &Card) -> Result<Vec<Step>, PlanError> {
    // The address comes from the scan, which only lets normalized ones through,
    // but a report may also have been loaded from a file.
    let pci = normalize_pci(&card.pci).ok_or(PlanError::UnknownCard)?;
    Ok(vec![bar_check(&pci), by_hand(StepKind::ScanAgain)])
}

fn resizable_bar(plan: &mut Plan, card: &Card, unlock: &Unlock) -> Result<(), PlanError> {
    let on = unlock.state == State::Reported;
    let enable = by_hand(StepKind::EnableBarInFirmware).reboots();
    let disable = by_hand(StepKind::DisableBarInFirmware).reboots();
    let wanted = matches!(plan.request.action, Action::Enable { .. });
    if on == wanted {
        return Err(PlanError::NothingToDo);
    }
    let (step, back) = if wanted {
        (enable, disable)
    } else {
        (disable, enable)
    };
    plan.links.extend([BAR_URL.into(), BAR_TOOL_URL.into()]);
    plan.steps.push(step);
    plan.verify = bar_checks(card)?;
    plan.undo.push(back);
    Ok(())
}

fn nvdriver(plan: &mut Plan) {
    plan.links
        .extend([NVDRIVER_INSTALL_URL.into(), NVDRIVER_PARAMETERS_URL.into()]);
    let docs = by_hand(StepKind::FollowProjectDocs {
        url: NVDRIVER_PARAMETERS_URL.into(),
    });
    plan.steps.push(docs.clone());
    plan.verify.push(by_hand(StepKind::ScanAgain));
    plan.undo.push(docs);
}

/// Two known chips of one generation that are not the same.
fn different_chips(report: &Report, pair: &Pair) -> bool {
    let (Some(a), Some(b)) = (report.card(&pair.a), report.card(&pair.b)) else {
        return false;
    };
    a.generation == b.generation && a.chip.is_some() && b.chip.is_some() && a.chip != b.chip
}

fn p2p_checks(report: &Report, pair: &Pair, enabled: bool) -> Result<Vec<Step>, PlanError> {
    let user = Privilege::User;
    let mut steps = vec![run(StepKind::CheckAllCards, user, &["nvidia-smi", "-L"])];
    if enabled {
        for pci in [&pair.a, &pair.b] {
            let pci = normalize_pci(pci).ok_or(PlanError::UnknownCard)?;
            steps.push(bar_check(&pci));
        }
    }
    for access in ["r", "w"] {
        let argv = ["nvidia-smi", "topo", "-p2p", access];
        steps.push(run(StepKind::CheckP2pMatrix, user, &argv));
    }
    if enabled {
        if different_chips(report, pair) {
            steps.push(by_hand(StepKind::FollowProjectDocs {
                url: P2P_CHIPS_URL.into(),
            }));
        }
        steps.push(by_hand(StepKind::CheckP2pData));
    }
    Ok(steps)
}

fn p2p(plan: &mut Plan, report: &Report, pair: &Pair) -> Result<(), PlanError> {
    let route = |id| pair.routes.iter().find(|r| r.id == id);
    let enable = matches!(plan.request.action, Action::Enable { .. });
    if let Some(route) = route(P2pRouteId::Nvdriver).filter(|r| r.availability.is_yes()) {
        plan.cautions = route.cautions.clone();
        plan.hurdles = route.hurdles.clone();
        nvdriver(plan);
        plan.verify = nvdriver_p2p_checks();
        return Ok(());
    }
    let route = route(P2pRouteId::PatchedOpenModules).ok_or(PlanError::UnknownUnlock)?;
    if let Availability::No { reason } = route.availability {
        return Err(PlanError::NotAvailable { reason });
    }
    plan.links.extend([P2P_URL.into(), P2P_GUIDE_URL.into()]);
    plan.cautions = route.cautions.clone();
    plan.hurdles = route.hurdles.clone();
    let has = |test: fn(&Hurdle) -> bool| route.hurdles.iter().any(test);
    let mixed = has(|h| *h == Hurdle::MixedGenerations);
    let option = "iommu=pt".to_owned();
    let build = by_hand(StepKind::BuildPatchedModules {
        url: P2P_URL.into(),
    });

    let mut forward = Vec::new();
    if has(|h| {
        matches!(
            h,
            Hurdle::BarTooSmall { .. } | Hurdle::BarSizeUnknown { .. }
        )
    }) {
        forward.push(by_hand(StepKind::EnableBarInFirmware).reboots());
    }
    let set_iommu = has(|h| matches!(h, Hurdle::IommuTranslates | Hurdle::IommuUnknown));
    if set_iommu {
        forward.push(by_hand(StepKind::SetKernelOptionByHand {
            option: option.clone(),
        }));
    }
    if has(|h| matches!(h, Hurdle::DriverVersionMismatch { .. })) {
        forward.push(by_hand(StepKind::InstallDriverVersion {
            version: P2P_DRIVER_VERSION.into(),
        }));
    }
    if has(|h| *h == Hurdle::SecureBootOn) {
        forward.push(by_hand(StepKind::EnrollSigningKey));
    }
    forward.push(build);
    if mixed {
        forward.push(by_hand(StepKind::PatchLibcuda {
            url: P2P_URL.into(),
        }));
    }
    forward.push(reboot());

    let mut back = vec![by_hand(StepKind::RestoreStockModules)];
    if mixed {
        back.push(by_hand(StepKind::RestoreLibcuda));
    }
    // When switching off, whoever set the option may need it for something else.
    if set_iommu || !enable {
        back.push(by_hand(StepKind::RemoveKernelOptionByHand {
            option,
            path: None,
        }));
    }
    back.push(reboot());

    plan.verify = p2p_checks(report, pair, enable)?;
    if enable {
        (plan.steps, plan.undo) = (forward, back);
    } else {
        (plan.steps, plan.undo) = (back, forward);
    }
    Ok(())
}
