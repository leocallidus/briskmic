//! Monotonic time only. None is different from zero latency.
use std::collections::VecDeque;
mod session;
pub use session::*;

#[derive(Default)]
pub struct Clock {
    probes: VecDeque<(i64, i64)>,
    last: i64,
}
impl Clock {
    pub fn sample(&mut self, t: [i64; 4]) -> Option<i64> {
        let [a, b, c, d] = t.map(i128::from);
        let rtt = d - a - (c - b);
        if d < a || c < b || !(0..=2_000_000_000).contains(&rtt) {
            return None;
        }
        let offset = i64::try_from(((b - a) + (c - d)) / 2).ok()?;
        if self.probes.len() == 20 {
            self.probes.pop_front();
        }
        self.probes.push_back((rtt as i64, offset));
        self.last = t[3];
        Some(rtt as i64)
    }
    pub fn offset(&self, now: i64) -> Option<i64> {
        if self.probes.len() < 5 || !(0..=2_000_000_000).contains(&now.checked_sub(self.last)?) {
            return None;
        }
        let mut selected: Vec<_> = self.probes.iter().copied().collect();
        selected.sort_unstable();
        selected.truncate(5);
        let bound = selected[0].0 / 2;
        selected.sort_unstable_by_key(|s| s.1);
        (bound.saturating_add(selected[4].1.saturating_sub(selected[0].1)) <= 15_000_000)
            .then_some(selected[2].1)
    }
}

#[derive(Default, Debug, Clone, Copy)]
pub struct Summary {
    pub current: Option<i64>,
    pub mean: Option<i64>,
    pub rtt: Option<i64>,
    pub expected: u32,
    pub missing: u32,
    pub fill: u32,
    pub target: u32,
    pub jitter: u32,
    pub underruns: u32,
    pub overruns: u32,
    pub elapsed: u32,
    pub peak: i32,
    pub maximum: Option<i64>,
    pub warning: bool,
}
impl Summary {
    pub fn loss(&self) -> Option<f32> {
        (self.expected > 0).then(|| 100.0 * self.missing as f32 / self.expected as f32)
    }
}
struct Point {
    at: i64,
    delay: Option<i64>,
    lost: bool,
    jitter: Option<u32>,
}
pub struct Window {
    points: VecDeque<Point>,
    warned: bool,
    first: Option<i64>,
    dry: VecDeque<i64>,
}
impl Default for Window {
    fn default() -> Self {
        Self {
            points: VecDeque::with_capacity(6200),
            warned: false,
            first: None,
            dry: VecDeque::with_capacity(32),
        }
    }
}
impl Window {
    pub fn add(&mut self, at: i64, delay: Option<i64>, lost: bool, jitter: Option<u32>) {
        self.first.get_or_insert(at);
        while self.points.len() >= 6200
            || self
                .points
                .front()
                .is_some_and(|p| at - p.at >= 30_000_000_000)
        {
            self.points.pop_front();
        }
        self.points.push_back(Point {
            at,
            delay,
            lost,
            jitter,
        });
    }
    pub fn dry(&mut self, at: i64) {
        if self.dry.len() == 32 {
            self.dry.pop_front();
        }
        self.dry.push_back(at);
    }
    pub fn report(&mut self, now: i64) -> Summary {
        let mut recent = Vec::with_capacity(220);
        let mut jitter = Vec::new();
        let (mut sum, mut count, mut missing, mut expected) = (0i64, 0, 0, 0);
        let mut last10 = (0, 0);
        let mut last15 = (0, 0);
        for p in &self.points {
            let age = now - p.at;
            if age >= 30_000_000_000 {
                continue;
            }
            if age < 10_000_000_000 {
                last10.0 += 1;
                last10.1 += p.lost as i32
            }
            if age < 15_000_000_000 {
                last15.0 += 1;
                last15.1 += p.lost as i32
            }
            expected += 1;
            missing += p.lost as u32;
            if let Some(d) = p.delay {
                sum += d;
                count += 1;
                if age < 1_000_000_000 {
                    recent.push(d)
                }
            }
            if let Some(j) = p.jitter {
                jitter.push(j)
            }
        }
        let dry = |s| {
            self.dry
                .iter()
                .filter(|&&t| now - t < s * 1_000_000_000i64)
                .count()
        };
        if last10.1 * 100 > last10.0 || dry(10i64) >= 3 {
            self.warned = true
        } else if last15.0 > 0 && last15.1 * 1000 < last15.0 * 3 && dry(15i64) == 0 {
            self.warned = false
        }
        recent.sort_unstable();
        jitter.sort_unstable();
        let n = recent.len();
        Summary {
            current: (n > 0).then(|| (recent[(n - 1) / 2] + recent[n / 2]) / 2),
            maximum: recent.last().copied(),
            mean: (count > 0).then(|| sum / count),
            missing,
            expected,
            warning: self.warned,
            jitter: if jitter.is_empty() {
                0
            } else {
                jitter[(jitter.len() * 95).div_ceil(100) - 1]
            },
            elapsed: self
                .first
                .map_or(0, |t| ((now - t) / 1_000_000).clamp(0, 30000) as u32),
            ..Default::default()
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reference() {
        let mut c = Clock::default();
        for _ in 0..5 {
            assert_eq!(c.sample([1000, 1015, 1016, 1011]), Some(10))
        }
        assert_eq!(1145 - 1100 - c.offset(1100).unwrap(), 35);
        assert_eq!(c.offset(4_000_000_000), None);
        let mut w = Window::default();
        assert_eq!(w.report(0).loss(), None);
        for i in 0..6000 {
            w.add(i * 5_000_000, (i >= 6).then_some(35000), i < 6, None);
        }
        let s = w.report(29995000000);
        assert_eq!(s.loss(), Some(0.1));
        assert_eq!(s.mean, Some(35000));
    }
    #[test]
    fn independent_windows_do_not_mix_two_directions() {
        let mut mic = Window::default();
        let mut spk = Window::default();
        for i in 0..6000 {
            let at = i * 5_000_000;
            mic.add(at, Some(20_000), i < 4 || (10..12).contains(&i), None);
            spk.add(at, Some(50_000), false, None);
        }
        let now = 29_995_000_000;
        let m = mic.report(now);
        let s = spk.report(now);
        assert_eq!(m.loss(), Some(0.1));
        assert_eq!(s.loss(), Some(0.0));
        assert_eq!(m.current, Some(20_000));
        assert_eq!(s.current, Some(50_000));
        // Empty window still reports missing value, not zero.
        let empty = Window::default().report(now);
        assert_eq!(empty.loss(), None);
        assert_eq!(empty.current, None);
    }
}
