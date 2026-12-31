//! Report-level inputs and paired simulations of hospital bed capacity.
use crate::{Error, Key};
use rayon::prelude::*;
use serde_json::Value;
use std::{collections::HashSet, fs::File, path::Path};

#[derive(Debug)]
pub struct Hospital {
    pub report: u64,
    pub state: String,
    pub beds: usize,
    pub discharges: usize,
    pub days: f64,
    pub cost_per_day: f64,
}

pub struct Cohort {
    pub rows: Vec<Hospital>,
    pub omitted: usize,
}

const FIELDS: [&str; 8] = [
    "rpt_rec_num",
    "state",
    "beds",
    "discharges",
    "ip_days",
    "total_costs",
    "inpatient_charges",
    "outpatient_charges",
];

fn missing(s: &str) -> bool {
    ["", ".", "NA", "N/A", "null", "NaN"]
        .iter()
        .any(|v| s.eq_ignore_ascii_case(v))
}

fn parse(fields: &[String]) -> Result<Option<Hospital>, String> {
    let mut nums = [0.; 8];
    let mut incomplete = false;
    for (i, field) in fields.iter().enumerate() {
        let s = field.trim();
        if missing(s) {
            incomplete = true;
        } else if i == 1 {
            if s.len() != 2 || !s.bytes().all(|b| b.is_ascii_uppercase()) {
                return Err("invalid state".into());
            }
        } else {
            let v = s
                .parse::<f64>()
                .map_err(|_| format!("invalid {}", FIELDS[i]))?;
            if !v.is_finite()
                || v < 0.
                || (v == 0. && i != 7)
                || (i <= 3
                    && (v.fract() != 0. || v > 9_007_199_254_740_991. || v >= usize::MAX as f64))
            {
                return Err(format!("out of range {}", FIELDS[i]));
            }
            nums[i] = v;
        }
    }
    if incomplete {
        return Ok(None);
    }
    let cost_per_day = nums[5] / nums[4] * (nums[6] / (nums[6] + nums[7]));
    if !cost_per_day.is_finite() || cost_per_day <= 0. {
        return Err("invalid daily cost".into());
    }
    Ok(Some(Hospital {
        report: nums[0] as u64,
        state: fields[1].trim().to_owned(),
        beds: nums[2] as usize,
        discharges: nums[3] as usize,
        days: nums[4],
        cost_per_day,
    }))
}

/// Read a CSV with named columns or a JSON array of objects. Preserve input order.
pub fn read(path: impl AsRef<Path>) -> Result<Cohort, Box<dyn std::error::Error>> {
    let path = path.as_ref();
    let mut rows = vec![];
    let mut omitted = 0;
    let mut seen = HashSet::new();
    let mut add = |i: usize, fields: Vec<String>| -> Result<(), String> {
        if let Some(h) = parse(&fields).map_err(|e| format!("record {}: {e}", i + 1))? {
            if !seen.insert(h.report) {
                return Err(format!("duplicate report {}", h.report));
            }
            rows.push(h);
        } else {
            omitted += 1;
        }
        Ok(())
    };
    if path
        .extension()
        .is_some_and(|s| s.eq_ignore_ascii_case("json"))
    {
        let records: Vec<Value> =
            serde_json::from_reader(std::io::BufReader::new(File::open(path)?))?;
        for (i, obj) in records.iter().enumerate() {
            if !obj.is_object() {
                return Err("expected JSON objects".into());
            }
            add(
                i,
                FIELDS
                    .iter()
                    .map(|&k| match &obj[k] {
                        Value::String(v) => v.clone(),
                        other => other.to_string(),
                    })
                    .collect(),
            )?;
        }
    } else {
        let mut reader = csv::ReaderBuilder::new()
            .trim(csv::Trim::All)
            .from_path(path)?;
        let headers = reader.headers()?;
        let mut idx = vec![];
        for name in FIELDS {
            if headers.iter().filter(|&h| h == name).count() != 1 {
                return Err(format!("expected one {name} column").into());
            }
            idx.push(headers.iter().position(|h| h == name).unwrap());
        }
        for (i, record) in reader.records().enumerate() {
            let record = record?;
            add(i, idx.iter().map(|&j| record[j].to_owned()).collect())?;
        }
    }
    if rows.is_empty() {
        return Err("no complete reports".into());
    }
    Ok(Cohort { rows, omitted })
}

/// Earliest free time of each identical server. Ordered arrivals allow one
/// replace-min per service, without scheduling separate release callbacks.
pub struct Fifo {
    free: Vec<f64>,
    last: f64,
}
impl Fifo {
    pub fn new(capacity: usize) -> Result<Self, Error> {
        if capacity == 0 {
            return Err(Error::InvalidInput);
        }
        let mut free = Vec::new();
        free.try_reserve_exact(capacity)
            .map_err(|_| Error::Overflow)?;
        free.resize(capacity, 0.);
        Ok(Self { free, last: 0. })
    }
    #[inline]
    pub fn seize(&mut self, at: f64, duration: f64) -> Result<f64, Error> {
        if !at.is_finite() || at < self.last || !crate::valid(duration) {
            return Err(Error::InvalidInput);
        }
        let start = self.free[0].max(at);
        let end = start + duration;
        if !end.is_finite() {
            return Err(Error::Overflow);
        }
        self.last = at;
        self.sift_down(0, end);
        Ok(start)
    }

    #[inline]
    fn sift_down(&mut self, mut i: usize, end: f64) {
        let times = &mut self.free;
        while 4 * i + 1 < times.len() {
            let first = 4 * i + 1;
            let mut j = first;
            for k in first + 1..(first + 4).min(times.len()) {
                if times[k] < times[j] {
                    j = k;
                }
            }
            if end <= times[j] {
                break;
            }
            times[i] = times[j];
            i = j;
        }
        times[i] = end;
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Outcomes {
    pub wait_days: f64,
    pub delayed: f64,
    pub cost: f64,
    pub bed_days: f64,
}

fn simulate_report(
    h: &Hospital,
    key: Key,
    multiplier: f64,
    force: f64,
) -> Result<[Outcomes; 2], Error> {
    if h.discharges == 0 || h.beds == 0 || !(h.days > 0. && h.cost_per_day > 0.) {
        return Err(Error::InvalidInput);
    }
    let n = h.discharges as f64;
    let gap = 365. / n;
    let los = multiplier * h.days / n;
    let mut base = Fifo::new(h.beds.min(h.discharges))?;
    let mut extra = Fifo::new(base.free.len() + 1)?;
    let mut split = false;
    let mut cursor = 0;
    let mut heap = false;
    let mut sums = [Outcomes::default(); 2];
    let mut at = 0.;
    const BLOCK: usize = 128;
    let mut gaps = [0.; BLOCK];
    let mut stays = [0.; BLOCK];
    for first in (0..h.discharges).step_by(BLOCK) {
        let len = (h.discharges - first).min(BLOCK);
        for i in 0..len {
            let k = key.child((first + i) as u64);
            gaps[i] = k.uniform(0);
            stays[i] = k.uniform(1);
        }
        for i in 0..len {
            gaps[i] = -gap * gaps[i].ln();
            stays[i] = -los * stays[i].ln();
        }
        for i in 0..len {
            at += gaps[i];
            let stay = stays[i];
            let span = if force * stay < f64::EPSILON {
                stay
            } else {
                -(-force * stay).exp_m1() / force
            };
            // Any idle bed produces the same FIFO start. Probe a bounded
            // number of slots, switching permanently to a heap under load.
            if !heap {
                let mut probes = 0;
                while base.free[cursor] > at && probes < 128 {
                    cursor += 1;
                    if cursor == base.free.len() {
                        cursor = 0;
                    }
                    probes += 1;
                }
                if base.free[cursor] <= at {
                    base.free[cursor] = at + stay;
                    if !base.free[cursor].is_finite() {
                        return Err(Error::Overflow);
                    }
                    let w = span * (-force * at).exp();
                    sums[0].bed_days += w;
                    sums[1].bed_days += w;
                    cursor += 1;
                    if cursor == base.free.len() {
                        cursor = 0;
                    }
                    continue;
                }
                for j in (0..base.free.len().div_ceil(4)).rev() {
                    base.sift_down(j, base.free[j]);
                }
                heap = true;
            }
            // Until the first delay the second arm has the same heap plus
            // one idle server. Insert that server at the root via its ancestor path.
            if !split && base.free[0] > at {
                let n = base.free.len();
                extra.free[..n].copy_from_slice(&base.free);
                let mut j = n;
                while j > 0 {
                    extra.free[j] = extra.free[(j - 1) / 4];
                    j = (j - 1) / 4;
                }
                extra.free[0] = 0.;
                split = true;
            }
            let a = base.free[0].max(at);
            base.sift_down(0, a + stay);
            let b = if split {
                let start = extra.free[0].max(at);
                extra.sift_down(0, start + stay);
                start
            } else {
                a
            };
            if !(a + stay).is_finite() {
                return Err(Error::Overflow);
            }
            let w = span * (-force * a).exp();
            sums[0].bed_days += w;
            sums[1].bed_days += if a == b { w } else { span * (-force * b).exp() };
            sums[0].wait_days += a - at;
            sums[1].wait_days += b - at;
            sums[0].delayed += f64::from(a > at);
            sums[1].delayed += f64::from(b > at);
        }
    }
    for arm in &mut sums {
        arm.cost = arm.bed_days * h.cost_per_day;
    }
    Ok(sums)
}

/// Baseline vs one more bed per facility. Simulate the reported volume to
/// completion. Each outer draw shares one uniform LOS multiplier across sites.
pub fn capacity_psa(
    rows: &[Hospital],
    draws: usize,
    seed: u64,
    half_width: f64,
    annual_force: f64,
) -> Result<Vec<[Outcomes; 2]>, Error> {
    if rows.is_empty()
        || draws == 0
        || !(0. ..1.).contains(&half_width)
        || !crate::valid(annual_force)
    {
        return Err(Error::InvalidInput);
    }
    let count = rows
        .iter()
        .try_fold(0usize, |s, h| s.checked_add(h.discharges))
        .ok_or(Error::Overflow)?;
    let n = rows.len();
    let jobs = draws.checked_mul(n).ok_or(Error::Overflow)?;
    if jobs > (isize::MAX as usize) / std::mem::size_of::<Result<[Outcomes; 2], Error>>() {
        return Err(Error::Overflow);
    }
    // Dispatch larger sites first so a single high-volume site cannot
    // dominate the last batch. Restore report order before reduction.
    let mut parts = vec![Err(Error::InvalidInput); jobs];
    let mut work: Vec<_> = parts.iter_mut().enumerate().collect();
    work.sort_unstable_by_key(|(i, _)| std::cmp::Reverse(rows[i % n].discharges));
    work.into_iter().par_bridge().for_each(|(i, slot)| {
        let root = Key::seed(seed).child((i / n) as u64);
        let scale = 1. + half_width * (2. * root.child(0).uniform(0) - 1.);
        let h = &rows[i % n];
        *slot = simulate_report(h, root.child(1).child(h.report), scale, annual_force / 365.);
    });
    parts
        .chunks_exact(n)
        .map(|chunk| {
            let mut totals = [Outcomes::default(); 2];
            for result in chunk {
                for (a, b) in totals.iter_mut().zip((*result)?) {
                    a.wait_days += b.wait_days;
                    a.delayed += b.delayed;
                    a.cost += b.cost;
                    a.bed_days += b.bed_days;
                }
            }
            for arm in &mut totals {
                for v in [
                    &mut arm.wait_days,
                    &mut arm.delayed,
                    &mut arm.cost,
                    &mut arm.bed_days,
                ] {
                    *v /= count as f64;
                    if !v.is_finite() {
                        return Err(Error::Overflow);
                    }
                }
            }
            Ok(totals)
        })
        .collect()
}
