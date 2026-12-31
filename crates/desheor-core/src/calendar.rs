use crate::Event;
#[derive(Clone, Copy)]
pub(crate) struct Item {
    pub time: f64,
    pub priority: i32,
    pub patient: usize,
    pub epoch: u64,
    pub event: Event,
    pub seq: u64,
}
impl Item {
    fn before(self, b: Self) -> bool {
        self.time < b.time
            || (self.time == b.time && (self.priority, self.seq) < (b.priority, b.seq))
    }
}
// Four contiguous children per parent. Move the hole, copying the inserted item once.
pub(crate) struct Calendar(Vec<Item>);
impl Calendar {
    pub fn new(n: usize) -> Self {
        Self(Vec::with_capacity(n))
    }
    pub fn push(&mut self, x: Item) {
        let a = &mut self.0;
        let mut i = a.len();
        a.push(x);
        while i > 0 {
            let p = (i - 1) / 4;
            if !x.before(a[p]) {
                break;
            }
            a[i] = a[p];
            i = p;
        }
        a[i] = x;
    }
    pub fn precedes_entry(&self) -> bool {
        self.0
            .first()
            .is_some_and(|x| x.time == 0. && x.priority < 0)
    }
    pub fn pop(&mut self) -> Option<Item> {
        let a = &mut self.0;
        let first = *a.first()?;
        let x = a.pop()?;
        if !a.is_empty() {
            let mut i = 0;
            loop {
                let mut j = 4 * i + 1;
                if j >= a.len() {
                    break;
                }
                for k in j + 1..(j + 4).min(a.len()) {
                    if a[k].before(a[j]) {
                        j = k
                    }
                }
                if !a[j].before(x) {
                    break;
                }
                a[i] = a[j];
                i = j;
            }
            a[i] = x;
        }
        Some(first)
    }
}
#[test]
fn sorted() {
    let mut h = Calendar::new(0);
    let mut v = vec![];
    for seq in 0..10000 {
        let x = Item {
            time: (seq * 319 % 53) as f64,
            priority: (seq % 7) as i32,
            patient: 0,
            epoch: 0,
            event: Event::Enter,
            seq,
        };
        h.push(x);
        v.push(x);
    }
    v.sort_by_key(|x| (x.time as i64, x.priority, x.seq));
    for x in v {
        assert_eq!(h.pop().unwrap().seq, x.seq)
    }
    assert!(h.pop().is_none())
}
