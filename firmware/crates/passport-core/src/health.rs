//! Time-based service policies. Testable with a virtual clock.
#[derive(Default)]
pub struct MotionGate {
    last: Option<u64>,
    fresh: u8,
}
impl MotionGate {
    /// Require three fresh samples. Invalidate the last reading after 200 ms.
    pub fn accept(&mut self, now: u64) -> bool {
        self.expire(now);
        self.last = Some(now);
        self.fresh = (self.fresh + 1).min(3);
        self.fresh == 3
    }
    pub fn expire(&mut self, now: u64) -> bool {
        if self.last.is_some_and(|t| now.saturating_sub(t) >= 200) {
            self.last = None;
            return core::mem::take(&mut self.fresh) == 3;
        }
        false
    }
}
#[derive(Default)]
pub struct Retry {
    failures: u8,
    deadline: u64,
}
impl Retry {
    pub fn ready(&self, now: u64) -> bool {
        now >= self.deadline
    }
    pub fn failed(&mut self, now: u64) {
        self.deadline = now.saturating_add(250 << self.failures);
        self.failures = (self.failures + 1).min(4);
    }
    pub fn success(&mut self) {
        *self = Self::default()
    }
}
#[test]
fn stale_and_recovery() {
    let mut g = MotionGate::default();
    assert!(!g.accept(0));
    assert!(!g.accept(20));
    assert!(g.accept(40));
    assert!(!g.expire(239));
    assert!(g.expire(240));
    assert!(!g.expire(241));
    assert!(!g.accept(250));
    assert!(!g.accept(270));
    assert!(g.accept(290));
}
#[test]
fn retry_is_bounded() {
    let mut r = Retry::default();
    let mut t = 0;
    for wait in [250, 500, 1000, 2000, 4000, 4000] {
        r.failed(t);
        t += wait;
        assert!(!r.ready(t - 1));
        assert!(r.ready(t));
    }
    r.success();
    r.failed(t);
    assert!(r.ready(t + 250));
}
