//! Least squares for report-level calibration. All covariance estimators use
//! the retained left singular vectors, never the inverse of X'X.
use crate::{Error, Key};
use nalgebra::{DMatrix, DVector};
use std::collections::BTreeMap;

pub enum Variance<'a> {
    Classical,
    Hc(u8),
    Cluster(u8, &'a [String]),
    Hac(usize),
    Bootstrap { replicates: usize, seed: u64 },
}

pub struct Fit {
    pub coefficients: Vec<f64>,
    pub standard_errors: Vec<f64>,
    pub rank: usize,
    pub condition: f64,
    pub max_leverage: f64,
    pub residual_sd: f64,
}

pub fn ols(x: &DMatrix<f64>, y: &DVector<f64>, variance: Variance<'_>) -> Result<Fit, Error> {
    let (n, p) = x.shape();
    if n != y.len() || p == 0 || n == 0 || !x.iter().chain(y).all(|v| v.is_finite()) {
        return Err(Error::InvalidInput);
    }
    let svd = x
        .clone()
        .try_svd(true, true, f64::EPSILON, 1000)
        .ok_or(Error::Overflow)?;
    let s = svd.singular_values;
    let tol = s[0] * n.max(p) as f64 * f64::EPSILON;
    let r = s.iter().take_while(|&&d| d > tol).count();
    if r == 0 || r >= n {
        return Err(Error::InvalidInput);
    }
    let u = svd.u.unwrap().columns(0, r).into_owned();
    let mut map = svd.v_t.unwrap().rows(0, r).transpose();
    for j in 0..r {
        map.column_mut(j).unscale_mut(s[j]);
    }
    let theta = u.tr_mul(y);
    let beta = &map * &theta;
    let resid = y - &u * theta;
    let df = (n - r) as f64;
    let sigma2 = resid.norm_squared() / df;
    let leverage = DVector::from_iterator(n, u.row_iter().map(|v| v.norm_squared()));
    let guard = n as f64 * f64::EPSILON;
    let mut meat = DMatrix::zeros(r, r);
    match variance {
        Variance::Classical => meat.fill_diagonal(sigma2),
        Variance::Hc(kind) if kind <= 3 => {
            for i in 0..n {
                let h = 1. - leverage[i];
                if kind >= 2 && h <= guard {
                    return Err(Error::InvalidInput);
                }
                let a = match kind {
                    1 => n as f64 / df,
                    2 => 1. / h,
                    3 => 1. / (h * h),
                    _ => 1.,
                };
                let v = u.row(i).transpose();
                meat.ger(a * resid[i].powi(2), &v, &v, 1.);
            }
        }
        Variance::Cluster(kind @ 1..=3, ids) if ids.len() == n => {
            let mut groups = BTreeMap::new();
            for (i, id) in ids.iter().enumerate() {
                if id.is_empty() {
                    return Err(Error::InvalidInput);
                }
                groups.entry(id).or_insert_with(Vec::new).push(i);
            }
            let g = groups.len() as f64;
            if g < 2. {
                return Err(Error::InvalidInput);
            }
            for indices in groups.values() {
                let block = u.select_rows(indices);
                let mut score = block.tr_mul(&resid.select_rows(indices));
                if kind > 1 {
                    // Project the cluster adjustment onto the small rank-r space.
                    let eig = (DMatrix::identity(r, r) - block.tr_mul(&block))
                        .try_symmetric_eigen(f64::EPSILON, 1000)
                        .ok_or(Error::Overflow)?;
                    let mut v = eig.eigenvectors.tr_mul(&score);
                    for (z, &d) in v.iter_mut().zip(&eig.eigenvalues) {
                        if d <= guard {
                            return Err(Error::InvalidInput);
                        }
                        *z /= if kind == 2 { d.sqrt() } else { d };
                    }
                    score = eig.eigenvectors * v;
                }
                meat.ger(1., &score, &score, 1.);
            }
            meat *= match kind {
                1 => g / (g - 1.) * (n - 1) as f64 / df,
                3 => (g - 1.) / g,
                _ => 1.,
            };
        }
        Variance::Hac(lags) if lags < n => {
            let mut scores = u.clone();
            for (i, mut row) in scores.row_iter_mut().enumerate() {
                row *= resid[i];
            }
            meat = scores.tr_mul(&scores);
            for lag in 1..=lags {
                let cross = scores.rows(lag, n - lag).tr_mul(&scores.rows(0, n - lag));
                meat += (&cross + cross.transpose()) * (1. - lag as f64 / (lags + 1) as f64);
            }
        }
        Variance::Bootstrap { replicates, seed } if replicates >= 2 => {
            let mut mean = DVector::zeros(r);
            for b in 0..replicates {
                let k = Key::seed(seed).child(b as u64);
                let ids: Vec<_> = (0..n)
                    .map(|i| (k.uniform(i as u64) * n as f64) as usize)
                    .collect();
                let m = u
                    .select_rows(&ids)
                    .try_svd(true, true, f64::EPSILON, 1000)
                    .ok_or(Error::Overflow)?;
                if m.singular_values[r - 1] <= guard {
                    return Err(Error::InvalidInput);
                }
                let draw = m
                    .solve(&y.select_rows(&ids), guard)
                    .map_err(|_| Error::InvalidInput)?;
                let diff = draw - &mean;
                mean += &diff / (b + 1) as f64;
                meat.ger(b as f64 / (b + 1) as f64, &diff, &diff, 1.);
            }
            meat /= (replicates - 1) as f64;
        }
        _ => return Err(Error::InvalidInput),
    }
    let covariance = &map * meat * map.transpose();
    let se = covariance.diagonal().map(f64::sqrt);
    let condition = s[0] / s[r - 1];
    if !beta.iter().chain(&se).all(|v| v.is_finite())
        || !sigma2.is_finite()
        || !condition.is_finite()
    {
        return Err(Error::Overflow);
    }
    Ok(Fit {
        coefficients: beta.as_slice().to_vec(),
        standard_errors: se.as_slice().to_vec(),
        rank: r,
        condition,
        max_leverage: leverage.max(),
        residual_sd: sigma2.sqrt(),
    })
}

pub fn length_of_stay(rows: &[crate::hospital::Hospital], method: &str) -> Result<Fit, Error> {
    let n = rows.len();
    let x = DMatrix::from_fn(n, 3, |i, j| match j {
        0 => 1.,
        1 => (rows[i].beds as f64).ln(),
        _ => (rows[i].discharges as f64).ln(),
    });
    let y = DVector::from_iterator(n, rows.iter().map(|h| (h.days / h.discharges as f64).ln()));
    let ids: Vec<_> = rows.iter().map(|h| h.state.clone()).collect();
    let m = method.to_ascii_lowercase();
    let v = if m == "classical" {
        Variance::Classical
    } else if let Some(k) = m.strip_prefix("hc") {
        Variance::Hc(k.parse().map_err(|_| Error::InvalidInput)?)
    } else if let Some(k) = m.strip_prefix("crv") {
        Variance::Cluster(k.parse().map_err(|_| Error::InvalidInput)?, &ids)
    } else if let Some(k) = m.strip_prefix("hac:") {
        Variance::Hac(k.parse().map_err(|_| Error::InvalidInput)?)
    } else if let Some(k) = m.strip_prefix("bootstrap:") {
        Variance::Bootstrap {
            replicates: k.parse().map_err(|_| Error::InvalidInput)?,
            seed: 42,
        }
    } else {
        return Err(Error::InvalidInput);
    };
    ols(&x, &y, v)
}
