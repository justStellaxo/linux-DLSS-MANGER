//! Peer-to-peer access between two cards.

use crate::pci::{Generation, NVIDIA};
use crate::report::*;
use crate::scan::{Context, clean, nvdriver_p2p, registry_dwords, strip_ansi};
use crate::upstream::P2P_DRIVER_VERSION;
use std::collections::BTreeMap;

type Matrix = BTreeMap<(u32, u32), String>;

/// Table of `nvidia-smi topo -p2p r|w`, keyed by row and column index.
fn matrix(text: &str) -> Matrix {
    let gpu = |word: &str| word.strip_prefix("GPU")?.parse::<u32>().ok();
    let text = strip_ansi(text);
    let mut columns: Vec<u32> = Vec::new();
    let mut cells = Matrix::new();
    for line in text.lines() {
        let words: Vec<_> = line.split_whitespace().collect();
        if words.first() == Some(&"Legend:") {
            break;
        }
        if columns.is_empty() {
            // The header holds nothing but card names.
            columns = words.iter().map_while(|w| gpu(w)).collect();
            if columns.len() != words.len() {
                columns.clear();
            }
        } else if let Some(row) = words.first().and_then(|w| gpu(w)) {
            for (column, code) in columns.iter().zip(&words[1..]) {
                cells.insert((row, *column), clean(code));
            }
        }
    }
    cells
}

pub(crate) fn pairs(context: &Context, cards: &[Card]) -> Vec<Pair> {
    let sources = context.sources;
    let matrices =
        [&sources.smi_p2p_read, &sources.smi_p2p_write].map(|text| text.as_deref().map(matrix));
    let cards: Vec<_> = cards.iter().filter(|c| c.vendor == NVIDIA).collect();
    let keys = registry_dwords(&sources.proc).filter(|k| k.contains("P2P"));
    let mut list = Vec::new();
    for (at, a) in cards.iter().enumerate() {
        for b in &cards[at + 1..] {
            let (state, mut evidence) = offered(context, &matrices, a, b);
            let mut nvdriver_on = false;
            if [a, b].iter().all(|c| c.driver == DriverKind::Nvdriver) {
                let (on_a, lines) = nvdriver_p2p(context, &a.pci);
                let (on_b, _) = nvdriver_p2p(context, &b.pci);
                nvdriver_on = on_a == Some(true) && on_b == Some(true);
                evidence.extend(lines);
            } else if let Some(keys) = &keys {
                evidence.push(Evidence {
                    source: Source::ModuleParameter {
                        module: "nvidia".into(),
                    },
                    time: None,
                    raw: format!("RegistryDwords={keys}"),
                });
            }
            list.push(Pair {
                a: a.pci.clone(),
                b: b.pci.clone(),
                state,
                evidence,
                routes: vec![
                    patched_modules(&context.host, a, b, keys.is_some()),
                    nvdriver(a, b, nvdriver_on),
                ],
            });
        }
    }
    list
}

/// All four cells must say OK: read and write, in both directions.
fn offered(
    context: &Context,
    matrices: &[Option<Matrix>; 2],
    a: &Card,
    b: &Card,
) -> (P2pState, Vec<Evidence>) {
    let unknown = |reason| P2pState::Unknown { reason };
    let index = |c: &Card| context.smi.get(&c.pci).map(|s| s.index);
    let (Some(i), Some(j)) = (index(a), index(b)) else {
        return (unknown(UnknownReason::NvidiaSmiMissing), Vec::new());
    };
    if matrices.iter().all(Option::is_none) {
        return (unknown(UnknownReason::NvidiaSmiMissing), Vec::new());
    }
    let mut evidence = Vec::new();
    let mut codes = Vec::new();
    for (matrix, access) in matrices.iter().zip(["read", "write"]) {
        for (from, to, key) in [(a, b, (i, j)), (b, a, (j, i))] {
            if let Some(code) = matrix.as_ref().and_then(|m| m.get(&key)) {
                evidence.push(Evidence {
                    source: Source::NvidiaSmi,
                    time: Some(context.sources.taken_at),
                    raw: format!("{access} {} -> {}: {code}", from.pci, to.pci),
                });
                codes.push(code.as_str());
            }
        }
    }
    let state = if let Some(code) = codes.iter().find(|c| !matches!(**c, "OK" | "U" | "X")) {
        P2pState::NotOffered {
            code: code.to_string(),
        }
    } else if codes.contains(&"U") {
        unknown(UnknownReason::DriverReportsUnknown)
    } else if codes == ["OK"; 4] {
        P2pState::OfferedUnverified
    } else {
        unknown(UnknownReason::MatrixIncomplete)
    };
    (state, evidence)
}

fn patched_modules(host: &Host, a: &Card, b: &Card, requested: bool) -> P2pRoute {
    let both = [a, b];
    let supported = |c: &Card| {
        matches!(
            c.generation,
            Generation::Ampere | Generation::Ada | Generation::Blackwell
        )
    };
    let availability = if !both.iter().all(|c| supported(c)) {
        Availability::No {
            reason: NoReason::GenerationUnsupported,
        }
    } else if both.iter().any(|c| c.driver == DriverKind::Nvdriver) {
        Availability::No {
            reason: NoReason::NvdriverBound,
        }
    } else {
        Availability::Yes {
            maturity: Maturity::Experimental,
        }
    };
    let mut route = P2pRoute {
        id: P2pRouteId::PatchedOpenModules,
        requested: requested && both.iter().all(|c| c.driver.is_nvidia()),
        availability,
        hurdles: Vec::new(),
        cautions: Vec::new(),
    };
    if !route.availability.is_yes() {
        return route;
    }
    let hurdles = &mut route.hurdles;
    for card in both {
        let pci = card.pci.clone();
        match (card.bar1_bytes, card.vram_bytes) {
            (Some(bar1_bytes), Some(vram_bytes)) if bar1_bytes < vram_bytes => {
                hurdles.push(Hurdle::BarTooSmall {
                    pci,
                    bar1_bytes,
                    vram_bytes,
                })
            }
            (Some(_), Some(_)) => {}
            _ => hurdles.push(Hurdle::BarSizeUnknown { pci }),
        }
    }
    match host.iommu {
        Iommu::Off | Iommu::Passthrough => {}
        Iommu::Translated => hurdles.push(Hurdle::IommuTranslates),
        Iommu::Unknown => hurdles.push(Hurdle::IommuUnknown),
    }
    for card in both {
        if !card.driver.is_nvidia() {
            if !hurdles.contains(&Hurdle::NotBoundToNvidia) {
                hurdles.push(Hurdle::NotBoundToNvidia);
            }
        } else if card.driver != DriverKind::NvidiaOpen {
            hurdles.push(Hurdle::DriverNotOpen {
                pci: card.pci.clone(),
            });
        }
    }
    if let Some(card) = both
        .iter()
        .find(|c| c.driver_version.as_deref() != Some(P2P_DRIVER_VERSION))
    {
        hurdles.push(Hurdle::DriverVersionMismatch {
            found: card.driver_version.clone(),
            needed: P2P_DRIVER_VERSION.into(),
        });
    }
    if a.generation != b.generation {
        hurdles.push(Hurdle::MixedGenerations);
    }
    if host.secure_boot == SecureBoot::On {
        hurdles.push(Hurdle::SecureBootOn);
    }
    route.cautions = [
        CautionKind::P2pLosesDataSilently,
        CautionKind::PassthroughWeakensDmaProtection,
        CautionKind::DriverLicense,
    ]
    .map(Caution::from)
    .to_vec();
    route
}

fn nvdriver(a: &Card, b: &Card, requested: bool) -> P2pRoute {
    let bound = [a, b].iter().all(|c| c.driver == DriverKind::Nvdriver);
    P2pRoute {
        id: P2pRouteId::Nvdriver,
        availability: if bound {
            Availability::Yes {
                maturity: Maturity::Experimental,
            }
        } else {
            Availability::No {
                reason: NoReason::NvdriverNotBound,
            }
        },
        requested,
        hurdles: Vec::new(),
        cautions: if bound {
            [
                CautionKind::P2pLosesDataSilently,
                CautionKind::NvdriverNotForDesktop,
                CautionKind::NvdriverFreeze,
            ]
            .map(Caution::from)
            .to_vec()
        } else {
            Vec::new()
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_matrix_with_terminal_codes() {
        let text = " \t\u{1b}[4mGPU0\tGPU1\tGPU2\u{1b}[0m\t\n GPU0\tX\tOK\tCNS\t\n GPU1\tOK\tX\tGNS\t\n GPU2\tCNS\tGNS\tX\t\n\nLegend:\n\n  X    = Self\n  GPU0 = trap\n";
        let cells = matrix(text);
        assert_eq!(cells.len(), 9);
        assert_eq!(cells[&(0, 1)], "OK");
        assert_eq!(cells[&(2, 0)], "CNS");
        assert_eq!(cells[&(1, 2)], "GNS");
    }

    #[test]
    fn survives_broken_matrices() {
        for text in [
            "",
            "GPU0",
            "GPUx GPU1\nGPU0",
            "\u{1b}[",
            "\u{1b}",
            "GPU0 GPU1\nGPU0\nGPU1 X OK OK OK",
        ] {
            matrix(text);
        }
        assert!(matrix("GPU0 X OK\nGPU1 OK X").is_empty());
    }
}
