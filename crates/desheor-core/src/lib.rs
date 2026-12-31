//! Continuous-time health economic simulation. Times use years except for hospital queues in days.
mod calendar;
mod des;
pub mod hospital;
pub mod inference;
mod psa;
pub use des::*;
pub use psa::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Error {
    InvalidInput,
    ResourceBusy,
    EventLimit,
    Overflow,
}
impl std::fmt::Display for Error {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{self:?}")
    }
}
impl std::error::Error for Error {}

/// Rates per year, point rewards, or accumulated present values.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Value {
    pub cost: f64,
    pub qaly: f64,
}
impl Value {
    pub fn new(cost: f64, qaly: f64) -> Self {
        Self { cost, qaly }
    }
    fn checked(self) -> Result<Self, Error> {
        if self.cost.is_finite() && self.qaly.is_finite() {
            Ok(self)
        } else {
            Err(Error::Overflow)
        }
    }
    pub fn add_value(&mut self, v: Self) {
        self.cost += v.cost;
        self.qaly += v.qaly;
    }
}
/// Continuous discount forces. Use ln(1 + annual effective rate) for conversion.
#[derive(Clone, Copy, Debug, Default)]
pub struct Discount {
    cost: f64,
    qaly: f64,
}
impl Discount {
    pub fn new(cost: f64, qaly: f64) -> Result<Self, Error> {
        if !valid(cost) || !valid(qaly) {
            return Err(Error::InvalidInput);
        }
        Ok(Self { cost, qaly })
    }
    #[inline]
    fn weight(r: f64, t: f64, dt: f64) -> f64 {
        if r == 0. {
            dt
        } else {
            let x = r * dt;
            let span = if x < f64::EPSILON {
                dt
            } else {
                -(-x).exp_m1() / r
            };
            (-r * t).exp() * span
        }
    }
    /// Integrate constant rates over [start, start + duration).
    #[inline]
    pub fn flow(self, start: f64, duration: f64, rates: Value) -> Result<Value, Error> {
        if !valid(start) || !valid(duration) {
            return Err(Error::InvalidInput);
        }
        if duration == 0. {
            rates.checked()?;
            return Ok(Value::default());
        }
        let c = Self::weight(self.cost, start, duration);
        let q = if self.qaly == self.cost {
            c
        } else {
            Self::weight(self.qaly, start, duration)
        };
        Value::new(rates.cost * c, rates.qaly * q).checked()
    }
    pub fn point(self, t: f64, v: Value) -> Result<Value, Error> {
        if !valid(t) {
            return Err(Error::InvalidInput);
        }
        Value::new(
            v.cost * (-self.cost * t).exp(),
            v.qaly * (-self.qaly * t).exp(),
        )
        .checked()
    }
}
fn valid(x: f64) -> bool {
    x.is_finite() && x >= 0.
}

#[inline]
fn mix(mut x: u64) -> u64 {
    x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
    x ^ (x >> 31)
}
/// Stateless, addressable random numbers. Reuse a key across strategy arms.
#[derive(Clone, Copy, Debug)]
pub struct Key(u64);
impl Key {
    pub fn seed(seed: u64) -> Self {
        Self(mix(seed))
    }
    #[inline]
    pub fn child(self, id: u64) -> Self {
        Self(mix(self
            .0
            .wrapping_add(id.wrapping_mul(0x9e3779b97f4a7c15))
            .wrapping_add(0xd1b54a32d192ed03)))
    }
    /// Open unit interval with 52 random bits. Assign each variate a distinct address.
    #[inline]
    pub fn uniform(self, address: u64) -> f64 {
        ((self.child(address).0 >> 12) as f64 + 0.5) * (1. / 4503599627370496.)
    }
    /// Independent cause-specific exponential clocks. Zero hazards are disabled.
    /// Exact ties go to the lower index. No finite arrival gives None.
    #[inline(always)]
    pub fn race(self, hazards: &[f64]) -> Result<Option<(usize, f64)>, Error> {
        let mut best = None;
        for (i, &h) in hazards.iter().enumerate() {
            if !valid(h) {
                return Err(Error::InvalidInput);
            }
            if h > 0. {
                let t = -self.uniform(i as u64).ln() / h;
                if t.is_finite() && best.is_none_or(|(_, s)| t < s) {
                    best = Some((i, t))
                }
            }
        }
        Ok(best)
    }

    /// Competing piecewise-constant hazards. Each row gives duration and
    /// cause rates. Retain the same exponential thresholds across intervals.
    pub fn piecewise_race<const C: usize>(
        self,
        segments: &[(f64, [f64; C])],
    ) -> Result<Option<(usize, f64)>, Error> {
        if C == 0 {
            return Err(Error::InvalidInput);
        }
        let mut remaining: [f64; C] = std::array::from_fn(|i| -self.uniform(i as u64).ln());
        let mut elapsed = 0.;
        let mut best = None;
        for &(duration, rates) in segments {
            if !valid(duration) || !rates.iter().all(|&h| valid(h)) {
                return Err(Error::InvalidInput);
            }
            if best.is_none() && duration > 0. {
                for (i, &h) in rates.iter().enumerate() {
                    if h == 0. {
                        continue;
                    }
                    let delay = remaining[i] / h;
                    if delay <= duration {
                        let t = elapsed + delay;
                        if best.is_none_or(|(_, s)| t < s) {
                            best = Some((i, t));
                        }
                    } else {
                        remaining[i] = (-duration).mul_add(h, remaining[i]).max(0.);
                    }
                }
            }
            elapsed += duration;
            if !elapsed.is_finite() {
                return Err(Error::Overflow);
            }
        }
        Ok(best)
    }
}

/// One treatment line with constant cause-specific hazards and an entry reward.
/// Progression on the last line ends follow-up. Use zero progression for a terminal line.
#[derive(Clone, Copy, Debug)]
pub struct Line {
    pub progression: f64,
    pub death: f64,
    pub rates: Value,
    pub entry: Value,
}
/// Independent-patient fast path. The callback can branch on history and update
/// arbitrary trackers captured by the closure. None ends follow-up.
#[inline]
pub fn lifetime(
    mut next: impl FnMut(usize, f64) -> Option<Line>,
    key: Key,
    horizon: f64,
    discount: Discount,
    max_lines: usize,
) -> Result<Value, Error> {
    if !valid(horizon) {
        return Err(Error::InvalidInput);
    }
    let mut t = 0.;
    let mut out = Value::default();
    for i in 0..=max_lines {
        if t >= horizon {
            break;
        }
        let Some(line) = next(i, t) else { break };
        if i == max_lines {
            return Err(Error::EventLimit);
        }
        let (cause, delay) = key
            .child(i as u64)
            .race(&[line.progression, line.death])?
            .unwrap_or((1, f64::INFINITY));
        let dt = delay.min(horizon - t);
        if line.entry != Value::default() {
            out.add_value(discount.point(t, line.entry)?)
        }
        out.add_value(discount.flow(t, dt, line.rates)?);
        if cause == 1 || delay >= horizon - t {
            break;
        }
        t += dt;
    }
    out.checked()
}

/// A validated set of fixed treatment sequences with a common discount force.
/// Evaluate arms in lockstep, sharing the two unit exponential variates at each line.
pub struct Strategies<const A: usize, const L: usize> {
    lines: [[Line; L]; A],
    horizon: f64,
    force: f64,
}
impl<const A: usize, const L: usize> Strategies<A, L> {
    pub fn new(lines: [[Line; L]; A], horizon: f64, force: f64) -> Result<Self, Error> {
        if A == 0 || L == 0 || !valid(horizon) || !valid(force) {
            return Err(Error::InvalidInput);
        }
        for line in lines.iter().flatten() {
            if !valid(line.progression) || !valid(line.death) {
                return Err(Error::InvalidInput);
            }
            line.rates.checked()?;
            line.entry.checked()?;
        }
        Ok(Self {
            lines,
            horizon,
            force,
        })
    }
    #[inline]
    pub fn evaluate(&self, key: Key) -> Result<[Value; A], Error> {
        let mut times = [0.; A];
        let mut sums = [Value::default(); A];
        for i in 0..L {
            let k = key.child(i as u64);
            let xp = if self.lines.iter().any(|arm| arm[i].progression > 0.) {
                -k.uniform(0).ln()
            } else {
                1.
            };
            let xd = -k.uniform(1).ln();
            let mut more = false;
            for a in 0..A {
                let t = times[a];
                if t >= self.horizon {
                    continue;
                }
                let l = self.lines[a][i];
                // Positive unit clocks divided by zero give +infinity, disabling the cause.
                let prog = xp / l.progression.abs();
                let death = xd / l.death.abs();
                let dt = prog.min(death).min(self.horizon - t);
                let w = Discount::weight(self.force, t, dt);
                if l.entry != Value::default() {
                    let f = (-self.force * t).exp();
                    sums[a].add_value(Value::new(l.entry.cost * f, l.entry.qaly * f));
                }
                sums[a].add_value(Value::new(l.rates.cost * w, l.rates.qaly * w));
                if prog <= death && prog < self.horizon - t {
                    times[a] += prog;
                    more = true
                } else {
                    times[a] = self.horizon
                }
            }
            if !more {
                break;
            }
        }
        for s in sums {
            s.checked()?;
        }
        Ok(sums)
    }
}
