use crate::{catalog, profile::Profile, storage};
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::Path};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Stats {
    pub n: usize,
    pub avg: f64,
    pub low: f64,
    pub p99: f64,
    pub peak: Option<f64>,
    pub fingerprint: String,
}
fn number(s: Option<&str>) -> Option<f64> {
    s?.trim()
        .parse::<f64>()
        .ok()
        .filter(|x| x.is_finite() && *x >= 0.0)
}
pub fn parse(data: &[u8]) -> Result<Stats> {
    ensure!(data.len() <= 64 * 1024 * 1024, "CSV größer als 64 MiB");
    let mut csv = csv::ReaderBuilder::new()
        .has_headers(false)
        .flexible(true)
        .from_reader(data);
    let mut cols = None;
    let mut frames = Vec::new();
    let mut peak = None::<f64>;
    for result in csv.records() {
        let row = result?;
        let Some((frame, mem)) = cols else {
            let index = |k: &str| row.iter().position(|v| v.trim().eq_ignore_ascii_case(k));
            if let Some(ft) = index("frametime") {
                cols = Some((ft, index("gpu_vram_used")));
            }
            continue;
        };
        let Some(ms) = number(row.get(frame)).filter(|x| *x > 0.0 && *x < 60000.) else {
            continue;
        };
        if let Some(m) = mem.and_then(|k| number(row.get(k))) {
            peak = Some(peak.unwrap_or_default().max(m));
        }
        frames.push(ms);
    }
    let n = frames.len();
    ensure!(
        n >= 100,
        "Mindestens 100 gültige MangoHud-Frametimes erforderlich"
    );
    frames.sort_by(f64::total_cmp);
    let fps = |samples: &[f64]| 1000. * samples.len() as f64 / samples.iter().sum::<f64>();
    Ok(Stats {
        n,
        avg: fps(&frames),
        low: fps(&frames[n - n.div_ceil(100)..]),
        p99: frames[(n * 99).div_ceil(100) - 1],
        peak,
        fingerprint: catalog::hash(data),
    })
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Run {
    pub profile: Profile,
    pub name: String,
    pub scene: String,
    pub system: String,
    pub point: usize,
    pub notes: String,
    pub stable: bool,
    pub stats: Stats,
    pub date: String,
    pub versions: String,
}
pub fn median(mut v: Vec<f64>) -> f64 {
    v.sort_by(f64::total_cmp);
    let mid = v.len() / 2;
    (v[mid] + v[(v.len() - 1) / 2]) / 2.
}
pub struct Group<'a> {
    pub sample: &'a Run,
    pub n: usize,
    pub fps: f64,
    pub low: f64,
    pub min: f64,
    pub max: f64,
    pub p99: f64,
    pub stable: bool,
}
pub fn compare<'a>(runs: &'a [Run], system: &str, scene: &str, point: usize) -> Vec<Group<'a>> {
    let mut sets = BTreeMap::<String, Vec<&Run>>::new();
    for run in runs
        .iter()
        .filter(|r| r.scene == scene && r.system == system && r.point == point)
    {
        let key = serde_json::to_string(&run.profile).unwrap_or_default();
        sets.entry(key).or_default().push(run);
    }
    let mut groups = Vec::new();
    for set in sets.values() {
        let fps: Vec<_> = set.iter().map(|r| r.stats.avg).collect();
        let min = fps.iter().copied().fold(f64::INFINITY, f64::min);
        let max = fps.iter().copied().fold(0., f64::max);
        groups.push(Group {
            sample: set[0],
            n: set.len(),
            min,
            max,
            fps: median(fps),
            low: median(set.iter().map(|r| r.stats.low).collect()),
            p99: median(set.iter().map(|r| r.stats.p99).collect()),
            stable: set.iter().all(|r| r.stable),
        });
    }
    groups.sort_by(|a, b| b.fps.total_cmp(&a.fps));
    groups
}
pub fn recommendation(groups: &[Group], point: usize) -> bool {
    if point == 0 {
        return false;
    }
    let mut valid = groups.iter().filter(|g| g.n >= 3 && g.stable);
    let (Some(first), Some(second)) = (valid.next(), valid.next()) else {
        return false;
    };
    std::ptr::eq(first, &groups[0])
        && first.min > second.max
        && first.low >= second.low * 0.97
        && valid.all(|g| first.min > g.max)
}
/// The stored runs of a game, none if there is no file yet.
pub fn load(path: &Path) -> Result<Vec<Run>> {
    match path.symlink_metadata() {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(vec![]),
        _ => storage::load(path).context("Gespeicherte Messungen nicht lesbar"),
    }
}
/// Adds runs to what the file holds now. A damaged file is never overwritten.
pub fn add(path: &Path, new: Vec<Run>) -> Result<Vec<Run>> {
    let mut runs = load(path)?;
    for run in new {
        ensure!(
            !runs
                .iter()
                .any(|r| r.stats.fingerprint == run.stats.fingerprint),
            "Eine identische Messung ist bereits gespeichert. Import abgebrochen."
        );
        runs.push(run)
    }
    storage::save(path, &runs)?;
    Ok(runs)
}
pub fn import(path: &Path) -> Result<Stats> {
    let f = std::fs::File::open(path)?;
    ensure!(f.metadata()?.is_file(), "Keine reguläre CSV-Datei");
    use std::io::Read;
    let mut bytes = Vec::new();
    f.take((64 << 20) + 1)
        .read_to_end(&mut bytes)
        .context("CSV nicht lesbar")?;
    parse(&bytes)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn slowest_percent() {
        let data = format!(
            "os,cpu\nLinux,test\nfps,frametime,gpu_vram_used\n{}10,100,6\n",
            "100,10,5\n".repeat(99)
        );
        let s = parse(data.as_bytes()).unwrap();
        assert_eq!(s.n, 100);
        assert_eq!(s.low, 10.);
        assert_eq!(s.p99, 10.);
        assert_eq!(s.peak, Some(6.));
        assert!((s.avg - 91.74).abs() < 0.01);
        assert!(parse(b"fps,frametime\n1,NaN").is_err())
    }
    fn run(n: usize) -> Run {
        Run {
            profile: Profile::preset(n % 2),
            name: "Test".into(),
            scene: "a".into(),
            system: "b".into(),
            point: 1,
            notes: String::new(),
            stable: true,
            date: String::new(),
            versions: String::new(),
            stats: Stats {
                n: 100,
                avg: 70.,
                low: 45.,
                p99: 16.,
                peak: None,
                fingerprint: n.to_string(),
            },
        }
    }
    #[test]
    fn stored_runs_are_never_overwritten() {
        let t = tempfile::tempdir().unwrap();
        let file = t.path().join("runs/a.json");
        assert!(load(&file).unwrap().is_empty());
        add(&file, vec![run(0)]).unwrap();
        // Another window has added a run in the meantime.
        assert_eq!(add(&file, vec![run(1), run(2)]).unwrap().len(), 3);
        assert!(add(&file, vec![run(3), run(1)]).is_err());
        assert_eq!(load(&file).unwrap().len(), 3);
        let whole = std::fs::read(&file).unwrap();
        let half = &whole[..whole.len() / 2];
        std::fs::write(&file, half).unwrap();
        let e = format!("{:#}", add(&file, vec![run(3)]).unwrap_err());
        assert!(e.contains("unvollständig"), "{e}");
        assert_eq!(std::fs::read(&file).unwrap(), half);
        let kept = storage::set_aside(&file).unwrap();
        assert_eq!(add(&file, vec![run(3)]).unwrap().len(), 1);
        assert_eq!(std::fs::read(kept).unwrap(), half);
    }
    #[test]
    fn only_compare_repeated_stable_runs() {
        let mut runs = Vec::new();
        for n in 0..6 {
            let mut r = run(n);
            if n % 2 == 1 {
                r.stats.avg = 90.
            }
            runs.push(r)
        }
        assert!(recommendation(&compare(&runs, "b", "a", 1), 1));
        assert!(compare(&runs, "changed", "a", 1).is_empty());
        runs[3].stable = false;
        assert!(!recommendation(&compare(&runs, "b", "a", 1), 1));
    }
}
