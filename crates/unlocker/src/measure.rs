//! Takes results of tests that the caller ran on the card.

use crate::klog::same_boot;
use crate::report::*;
use serde::{Deserialize, Serialize};

/// Below this ratio the rate counts as throttled.
///
/// Not calibrated: chosen from a few public numbers around 0.5 (locked) and 1
/// (unlocked), never checked on real cards.
pub const THROTTLED_BELOW: f64 = 0.7;
/// Above this ratio the rate counts as full. Not calibrated either.
pub const FULL_ABOVE: f64 = 0.85;

/// When a measurement was taken.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Stamp {
    /// `/proc/sys/kernel/random/boot_id` at that time.
    pub boot_id: String,
    /// Seconds since the Unix epoch at the start of the measurement.
    pub time: u64,
    /// `/sys/power/suspend_stats/success` at that time. Decides when the
    /// kernel log is not readable.
    pub suspend_count: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TensorMeasurement {
    pub pci: String,
    /// Throughput of BF16 with FP32 accumulation divided by that of FP16 with
    /// FP16 accumulation. Turing has no BF16; use FP16 with FP32 accumulation.
    pub ratio: f64,
    pub stamp: Stamp,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct P2pMeasurement {
    pub a: String,
    pub b: String,
    pub result: P2pResult,
    pub stamp: Stamp,
}

/// Outcome of copying a pattern directly between the cards in both directions
/// and comparing every byte. A copy through host memory proves nothing.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case")]
pub enum P2pResult {
    Match { gb_per_s: f64 },
    Mismatch,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Rejection {
    UnknownCard,
    UnknownPair,
    InvalidValue,
    OtherBoot,
    BeforeLastSuspend,
    /// The machine may have slept since, and nothing can tell.
    SuspendUnknown,
    /// The driver offers no P2P, so the copy took another way.
    PairNotOffered,
}

impl std::fmt::Display for Rejection {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&crate::text::Text::text(self, crate::text::Lang::En))
    }
}

impl std::error::Error for Rejection {}

pub fn rate(ratio: f64) -> Rate {
    if ratio < THROTTLED_BELOW {
        Rate::Throttled
    } else if ratio > FULL_ABOVE {
        Rate::Full
    } else {
        Rate::Unclear
    }
}

fn check_stamp(host: &Host, stamp: &Stamp) -> Result<(), Rejection> {
    match &host.boot_id {
        Some(own) if same_boot(own, &stamp.boot_id) => {}
        _ => return Err(Rejection::OtherBoot),
    }
    let counts = host.suspend_count.zip(stamp.suspend_count);
    if counts.is_some_and(|(now, then)| then < now) {
        return Err(Rejection::BeforeLastSuspend);
    }
    match host.last_sleep {
        Some(Sleep {
            time: Some(time), ..
        }) if stamp.time <= time => Err(Rejection::BeforeLastSuspend),
        Some(Sleep { time: Some(_), .. }) => Ok(()),
        // The counter does not include hibernation.
        Some(Sleep {
            kind: SleepKind::Hibernation,
            time: None,
        }) => Err(Rejection::SuspendUnknown),
        Some(_) if counts.is_none() => Err(Rejection::SuspendUnknown),
        None if host.kernel_log != LogAccess::Readable
            && counts.is_none()
            && host.suspend_count != Some(0) =>
        {
            Err(Rejection::SuspendUnknown)
        }
        _ => Ok(()),
    }
}

/// Enters a tensor measurement. The report should be fresh: sleep after the
/// scan is not visible in it.
///
/// An unlock turns into [`State::Measured`] only if it was asked for on this
/// card. [`Card::tensor_rate`] is set in any case, as some cards run at full
/// rate without an unlock.
pub fn apply_tensor_measurement(
    report: &mut Report,
    measurement: &TensorMeasurement,
) -> Result<Rate, Rejection> {
    let pci = crate::normalize_pci(&measurement.pci).ok_or(Rejection::UnknownCard)?;
    let card = report
        .cards
        .iter_mut()
        .find(|c| c.pci == pci && c.vendor == crate::pci::NVIDIA)
        .ok_or(Rejection::UnknownCard)?;
    let ratio = measurement.ratio;
    if !ratio.is_finite() || ratio <= 0.0 {
        return Err(Rejection::InvalidValue);
    }
    check_stamp(&report.host, &measurement.stamp)?;
    let rate = rate(ratio);
    let time = measurement.stamp.time;
    card.tensor_rate = Some(TensorRate { ratio, rate, time });
    let tensor = |u: &Unlock| {
        matches!(
            u.id,
            UnlockId::GpuUnlock | UnlockId::TuringUnlock | UnlockId::NvdriverTensor
        ) && !matches!(u.state, State::NotPresent | State::InstalledNotRequested)
    };
    // One that reported success explains the rate better than one only asked for.
    let done = |u: &Unlock| matches!(u.state, State::Reported | State::Measured { .. });
    let only_done = card.unlocks.iter().any(|u| tensor(u) && done(u));
    let after = if slept(&report.host) {
        AfterSuspend::Confirmed
    } else {
        AfterSuspend::NoSuspendSeen
    };
    for unlock in &mut card.unlocks {
        if tensor(unlock) && (!only_done || done(unlock)) {
            // A slow result does not refute a reported failure, it confirms it.
            let known_failure =
                matches!(unlock.state, State::Failed { .. } | State::LostAfterResume);
            if rate == Rate::Full || !known_failure {
                unlock.state = State::Measured { ratio, rate };
                unlock.after_suspend = after;
            }
            unlock.evidence.retain(|e| e.source != Source::Measurement);
            unlock.evidence.push(Evidence {
                source: Source::Measurement,
                time: Some(time),
                raw: format!("ratio={ratio:.3}"),
            });
        }
    }
    Ok(rate)
}

fn slept(host: &Host) -> bool {
    host.last_sleep.is_some() || host.suspend_count.is_some_and(|c| c > 0)
}

/// Enters a P2P data check.
pub fn apply_p2p_measurement(
    report: &mut Report,
    measurement: &P2pMeasurement,
) -> Result<(), Rejection> {
    let at = report
        .pair_index(&measurement.a, &measurement.b)
        .ok_or(Rejection::UnknownPair)?;
    check_stamp(&report.host, &measurement.stamp)?;
    let pair = &mut report.pairs[at];
    let (state, raw) = match measurement.result {
        P2pResult::Match { gb_per_s } => {
            if !gb_per_s.is_finite() || gb_per_s <= 0.0 {
                return Err(Rejection::InvalidValue);
            }
            if matches!(pair.state, P2pState::NotOffered { .. }) {
                return Err(Rejection::PairNotOffered);
            }
            (
                P2pState::Verified { gb_per_s },
                format!("match gb_per_s={gb_per_s:.2}"),
            )
        }
        P2pResult::Mismatch => (P2pState::DataMismatch, "mismatch".into()),
    };
    pair.state = state;
    pair.evidence.retain(|e| e.source != Source::Measurement);
    pair.evidence.push(Evidence {
        source: Source::Measurement,
        time: Some(measurement.stamp.time),
        raw,
    });
    Ok(())
}
