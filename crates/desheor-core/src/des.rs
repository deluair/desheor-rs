use crate::{
    Discount, Error, Key, Value,
    calendar::{Calendar, Item},
    valid,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    Enter,
    Clinical(u32),
    Start(usize),
    Finish(usize),
}
#[derive(Debug)]
pub struct Patient<T> {
    pub tracker: T,
    pub value: Value,
    pub wait: f64,
    pub exit: f64,
    pub terminated: bool,
}
#[derive(Default, Debug)]
pub struct Usage {
    pub starts: usize,
    pub completed: usize,
    pub busy_time: f64,
    pub peak_queue: usize,
    pub wait_time: f64,
    pub withdrawn: usize,
    pub interrupted: usize,
    pub waiting_at_horizon: usize,
    pub busy_at_horizon: usize,
}
pub struct Report<T> {
    pub patients: Vec<Patient<T>>,
    pub resources: Vec<Usage>,
}
struct Pool {
    capacity: usize,
    busy: usize,
    head: Option<usize>,
    tail: Option<usize>,
    queued: usize,
    stats: Usage,
}
#[derive(Default)]
struct Slot {
    prev: Option<usize>,
    next: Option<usize>,
    resource: Option<usize>,
    active: bool,
    started: bool,
    since: f64,
    duration: f64,
    token: u64,
    epoch: u64,
    last: f64,
    rates: Value,
}
struct Agenda {
    heap: Calendar,
    seq: u64,
    horizon: f64,
}
impl Agenda {
    fn put(
        &mut self,
        patient: usize,
        time: f64,
        event: Event,
        priority: i32,
        epoch: u64,
    ) -> Result<(), Error> {
        if time > self.horizon {
            return Ok(());
        }
        self.seq = self.seq.checked_add(1).ok_or(Error::Overflow)?;
        self.heap.push(Item {
            patient,
            time,
            event,
            priority,
            epoch,
            seq: self.seq,
        });
        Ok(())
    }
}
#[derive(Default)]
struct Action {
    cancel: bool,
    stop: bool,
    request: Option<(usize, f64)>,
}
/// One event callback. Service changes are committed when the callback returns.
pub struct Context<'a> {
    id: usize,
    now: f64,
    pub key: Key,
    slot: &'a mut Slot,
    agenda: &'a mut Agenda,
    action: Action,
    discount: Discount,
    value: &'a mut Value,
}
impl Context<'_> {
    pub fn id(&self) -> usize {
        self.id
    }
    pub fn now(&self) -> f64 {
        self.now
    }
    pub fn rates(&mut self, rates: Value) {
        self.slot.rates = rates
    }
    pub fn reward(&mut self, v: Value) -> Result<(), Error> {
        self.value.add_value(self.discount.point(self.now, v)?);
        Ok(())
    }
    /// Lower priority numbers execute first, then insertion order. System events use zero.
    pub fn schedule(&mut self, delay: f64, priority: i32, code: u32) -> Result<(), Error> {
        if !valid(delay) {
            return Err(Error::InvalidInput);
        }
        self.agenda.put(
            self.id,
            self.now + delay,
            Event::Clinical(code),
            priority,
            self.slot.epoch,
        )
    }
    /// Invalidate all prior clinical appointments, leaving service untouched.
    pub fn reset_clocks(&mut self) {
        self.slot.epoch += 1
    }
    pub fn request(&mut self, resource: usize, duration: f64) -> Result<(), Error> {
        if !valid(duration) {
            return Err(Error::InvalidInput);
        }
        if self.action.request.is_some() || (!self.action.cancel && self.slot.resource.is_some()) {
            return Err(Error::ResourceBusy);
        }
        self.action.request = Some((resource, duration));
        Ok(())
    }
    pub fn cancel_service(&mut self) {
        self.action.cancel = true;
        self.action.request = None
    }
    pub fn terminate(&mut self) {
        self.action.stop = true
    }
}
struct World {
    slots: Vec<Slot>,
    pools: Vec<Pool>,
    agenda: Agenda,
}
impl World {
    fn unlink(&mut self, id: usize, r: usize) {
        let pool = &mut self.pools[r];
        let (prev, next) = (self.slots[id].prev, self.slots[id].next);
        if let Some(p) = prev {
            self.slots[p].next = next
        } else {
            pool.head = next
        }
        if let Some(n) = next {
            self.slots[n].prev = prev
        } else {
            pool.tail = prev
        }
        pool.queued -= 1;
    }
    fn grant<T>(&mut self, r: usize, t: f64, people: &mut [Patient<T>]) -> Result<(), Error> {
        if self.pools[r].busy == self.pools[r].capacity {
            return Ok(());
        }
        let Some(id) = self.pools[r].head else {
            return Ok(());
        };
        self.unlink(id, r);
        let pool = &mut self.pools[r];
        pool.busy += 1;

        let s = &mut self.slots[id];
        people[id].wait += t - s.since;
        pool.stats.wait_time += t - s.since;
        s.active = true;
        s.started = false;
        s.since = t;
        self.agenda.put(id, t, Event::Start(r), 0, s.token)?;
        self.agenda
            .put(id, t + s.duration, Event::Finish(r), 0, s.token)
    }
    fn release<T>(&mut self, id: usize, t: f64, people: &mut [Patient<T>]) -> Result<(), Error> {
        let s = &mut self.slots[id];
        let Some(r) = s.resource.take() else {
            return Ok(());
        };
        s.token += 1;
        if s.active {
            s.active = false;
            let pool = &mut self.pools[r];
            pool.busy -= 1;
            pool.stats.busy_time += t - s.since;
            self.grant(r, t, people)
        } else {
            people[id].wait += t - s.since;
            self.pools[r].stats.wait_time += t - s.since;
            self.pools[r].stats.withdrawn += 1;
            self.unlink(id, r);
            Ok(())
        }
    }
    fn apply<T>(
        &mut self,
        id: usize,
        t: f64,
        action: Action,
        people: &mut [Patient<T>],
    ) -> Result<(), Error> {
        if action.stop || action.cancel {
            if let Some(r) = self.slots[id].resource
                && self.slots[id].active
            {
                if self.slots[id].started {
                    self.pools[r].stats.interrupted += 1;
                } else {
                    self.pools[r].stats.withdrawn += 1;
                }
            }
            self.release(id, t, people)?
        }
        if action.stop {
            people[id].exit = t;
            people[id].terminated = true;
            return Ok(());
        }
        if let Some((r, duration)) = action.request {
            let pool = self.pools.get_mut(r).ok_or(Error::InvalidInput)?;
            if let Some(tail) = pool.tail {
                self.slots[tail].next = Some(id)
            } else {
                pool.head = Some(id)
            }
            let s = &mut self.slots[id];
            s.prev = pool.tail;
            s.next = None;
            s.resource = Some(r);
            s.duration = duration;
            s.since = t;
            pool.tail = Some(id);
            pool.queued += 1;
            pool.stats.peak_queue = pool.stats.peak_queue.max(if pool.busy == pool.capacity {
                pool.queued
            } else {
                0
            });
            self.grant(r, t, people)?;
        }
        Ok(())
    }
}
/// All trackers enter at zero. Use a delayed clinical event for staggered arrivals.
/// Events at the horizon are included. The limit counts popped items including stale ones.
pub fn simulate<T, F>(
    trackers: Vec<T>,
    capacities: &[usize],
    horizon: f64,
    discount: Discount,
    key: Key,
    limit: u64,
    mut model: F,
) -> Result<Report<T>, Error>
where
    F: FnMut(&mut T, Event, &mut Context<'_>) -> Result<(), Error>,
{
    if !valid(horizon) || capacities.contains(&0) {
        return Err(Error::InvalidInput);
    }
    let n = trackers.len();
    let mut people: Vec<_> = trackers
        .into_iter()
        .map(|tracker| Patient {
            tracker,
            value: Value::default(),
            wait: 0.,
            exit: horizon,
            terminated: false,
        })
        .collect();
    let mut w = World {
        slots: (0..n).map(|_| Slot::default()).collect(),
        pools: capacities
            .iter()
            .map(|&capacity| Pool {
                capacity,
                busy: 0,
                head: None,
                tail: None,
                queued: 0,
                stats: Usage::default(),
            })
            .collect(),
        agenda: Agenda {
            heap: Calendar::new(n),
            seq: 0,
            horizon,
        },
    };
    // Entries precede all later insertions at (0, 0), but not urgent callbacks.
    let mut entering = 0;
    let mut left = limit;
    loop {
        let x = if entering < n && !w.agenda.heap.precedes_entry() {
            entering += 1;
            Item {
                patient: entering - 1,
                time: 0.,
                event: Event::Enter,
                priority: 0,
                epoch: 0,
                seq: 0,
            }
        } else if let Some(x) = w.agenda.heap.pop() {
            x
        } else {
            break;
        };
        left = left.checked_sub(1).ok_or(Error::EventLimit)?;
        let id = x.patient;
        let s = &w.slots[id];
        if people[id].terminated {
            continue;
        }
        match x.event {
            Event::Clinical(_) if s.epoch != x.epoch => continue,
            Event::Start(_) | Event::Finish(_) if s.token != x.epoch => continue,
            Event::Start(r) => {
                w.pools[r].stats.starts += 1;
                w.slots[id].started = true;
            }
            Event::Finish(r) => {
                w.pools[r].stats.completed += 1;
                w.release(id, x.time, &mut people)?;
            }
            _ => {}
        }
        let p = &mut people[id];
        let s = &mut w.slots[id];
        p.value
            .add_value(discount.flow(s.last, x.time - s.last, s.rates)?);
        s.last = x.time;
        let mut ctx = Context {
            id,
            now: x.time,
            key: key.child(id as u64),
            slot: s,
            agenda: &mut w.agenda,
            action: Action::default(),
            discount,
            value: &mut p.value,
        };
        model(&mut p.tracker, x.event, &mut ctx)?;
        let action = ctx.action;
        w.apply(id, x.time, action, &mut people)?;
    }
    for (p, s) in people.iter_mut().zip(w.slots) {
        p.value
            .add_value(discount.flow(s.last, p.exit - s.last, s.rates)?);
        p.value.checked()?;
        if let Some(r) = s.resource {
            if s.active {
                w.pools[r].stats.busy_at_horizon += 1;
                w.pools[r].stats.busy_time += horizon - s.since
            } else {
                w.pools[r].stats.waiting_at_horizon += 1;
                w.pools[r].stats.wait_time += horizon - s.since;
                p.wait += horizon - s.since
            }
        }
    }
    if w.pools
        .iter()
        .any(|p| !p.stats.busy_time.is_finite() || !p.stats.wait_time.is_finite())
    {
        return Err(Error::Overflow);
    }
    Ok(Report {
        patients: people,
        resources: w.pools.into_iter().map(|p| p.stats).collect(),
    })
}
