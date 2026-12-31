use crate::{Error, Key, Value};
use rayon::prelude::*;

/// Outer parameter draw and a separate patient stream for paired population simulations.
pub fn population_psa<P, F, G, const A: usize>(
    seed: u64,
    draws: usize,
    parameters: F,
    simulate: G,
) -> Result<Vec<[Value; A]>, Error>
where
    F: Fn(Key) -> P + Sync,
    G: Fn(&P, Key, usize) -> Result<Value, Error> + Sync,
{
    if draws == 0 || A == 0 {
        return Err(Error::InvalidInput);
    }
    (0..draws)
        .into_par_iter()
        .map(|i| {
            let key = Key::seed(seed).child(i as u64);
            let p = parameters(key.child(0));
            let mut row = [Value::default(); A];
            for (a, v) in row.iter_mut().enumerate() {
                *v = simulate(&p, key.child(1), a)?.checked()?;
            }
            Ok(row)
        })
        .collect()
}

/// Nested parallel PSA, returning paired arm means in draw order.
/// Fixed block boundaries and ordered summation make results thread-count invariant.
pub fn psa<P: Sync, F, G, const A: usize>(
    seed: u64,
    draws: usize,
    patients: usize,
    parameters: F,
    patient: G,
) -> Result<Vec<[Value; A]>, Error>
where
    F: Fn(Key) -> P + Sync,
    G: Fn(&P, Key, usize) -> Result<Value, Error> + Sync,
{
    paired_psa(seed, draws, patients, parameters, |p, key| {
        let mut row = [Value::default(); A];
        for (arm, v) in row.iter_mut().enumerate() {
            *v = patient(p, key, arm)?;
        }
        Ok(row)
    })
}

/// Compute all strategies together to reuse patient covariates and common clocks.
pub fn paired_psa<P: Sync, F, G, const A: usize>(
    seed: u64,
    draws: usize,
    patients: usize,
    parameters: F,
    patient: G,
) -> Result<Vec<[Value; A]>, Error>
where
    F: Fn(Key) -> P + Sync,
    G: Fn(&P, Key) -> Result<[Value; A], Error> + Sync,
{
    indexed_psa(seed, draws, patients, parameters, |p, _, key| {
        patient(p, key)
    })
}

/// Pair strategies on the same empirical row and the same patient stream.
pub fn indexed_psa<P: Sync, F, G, const A: usize>(
    seed: u64,
    draws: usize,
    patients: usize,
    parameters: F,
    patient: G,
) -> Result<Vec<[Value; A]>, Error>
where
    F: Fn(Key) -> P + Sync,
    G: Fn(&P, usize, Key) -> Result<[Value; A], Error> + Sync,
{
    if patients == 0 || draws == 0 || A == 0 {
        return Err(Error::InvalidInput);
    }
    (0..draws)
        .into_par_iter()
        .map(|draw| {
            let root = Key::seed(seed).child(draw as u64);
            let p = parameters(root.child(0));
            let key = root.child(1);
            const BLOCK: usize = 1024;
            let parts: Vec<_> = (0..patients.div_ceil(BLOCK))
                .into_par_iter()
                .map(|i| {
                    let mut sum = [Value::default(); A];
                    let start = i * BLOCK;
                    for id in start..start.saturating_add(BLOCK).min(patients) {
                        let row = patient(&p, id, key.child(id as u64))?;
                        for a in 0..A {
                            sum[a].add_value(row[a]);
                        }
                    }
                    Ok::<_, Error>(sum)
                })
                .collect();
            let mut total = [Value::default(); A];
            for part in parts {
                let row = part?;
                for a in 0..A {
                    total[a].add_value(row[a]);
                }
            }
            for v in &mut total {
                v.cost /= patients as f64;
                v.qaly /= patients as f64;
                v.checked()?;
            }
            Ok(total)
        })
        .collect()
}

/// Paired incremental net monetary benefit over independent outer draws.
#[derive(Debug)]
pub struct NetBenefit {
    pub mean: f64,
    pub mcse: f64,
    pub positive_fraction: f64,
    pub independent_variance: f64,
    pub paired_variance: f64,
}

pub fn net_benefit(rows: &[[Value; 2]], threshold: f64) -> Result<NetBenefit, Error> {
    if rows.len() < 2 || !crate::valid(threshold) {
        return Err(Error::InvalidInput);
    }
    let mut means = [0.; 3];
    let mut m2 = [0.; 3];
    let mut positive = 0;
    for (i, &[a, b]) in rows.iter().enumerate() {
        let delta = threshold.mul_add(b.qaly - a.qaly, a.cost - b.cost);
        positive += usize::from(delta > 0.);
        let x = [
            threshold.mul_add(a.qaly, -a.cost),
            threshold.mul_add(b.qaly, -b.cost),
            delta,
        ];
        for j in 0..3 {
            let d = x[j] - means[j];
            means[j] += d / (i + 1) as f64;
            m2[j] += d * (x[j] - means[j]);
        }
    }
    let n = rows.len() as f64;
    let paired_variance = m2[2] / (n - 1.);
    let independent_variance = m2[0] / (n - 1.) + m2[1] / (n - 1.);
    if !crate::valid(paired_variance) || !crate::valid(independent_variance) {
        return Err(Error::Overflow);
    }
    Ok(NetBenefit {
        mean: means[2],
        mcse: (paired_variance / n).sqrt(),
        positive_fraction: positive as f64 / n,
        paired_variance,
        independent_variance,
    })
}
