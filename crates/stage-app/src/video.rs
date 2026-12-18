use serde::{Deserialize, Serialize};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default, Deserialize, Serialize)]
#[serde(tag = "mode", rename_all = "snake_case")]
pub enum Resolution {
    #[default]
    Window,
    Scale {
        percent: u32,
    },
    Fixed {
        width: u32,
        height: u32,
    },
}

impl Resolution {
    pub fn dimensions(self, w: u32, h: u32) -> (u32, u32) {
        let (x, y) = match self {
            Self::Window => (w, h),
            Self::Scale { percent } => {
                let scale = |v: u32| (v * percent.clamp(25, 200) + 50) / 100;
                (scale(w), scale(h))
            }
            Self::Fixed { width, height } => (width.clamp(160, 3840), height.clamp(160, 3840)),
        };
        // Bound 4x MSAA allocations to a 4K pixel budget, retaining the requested ratio.
        let factor = 1f64
            .min(3840. / x.max(y).max(1) as f64)
            .min((8294400. / (x.max(1) as f64 * y.max(1) as f64)).sqrt());
        let dim = |v: u32| ((v as f64 * factor).floor() as u32).max(1);
        (dim(x), dim(y))
    }
}
pub fn valid_limit(fps: u32) -> bool {
    matches!(fps, 0 | 24 | 30 | 50 | 60 | 120 | 240)
}

pub struct FrameClock {
    pub next: Instant,
    pub fps: f32,
    since: Instant,
    frames: u32,
}
impl FrameClock {
    pub fn new(now: Instant) -> Self {
        Self {
            next: now,
            fps: 0.,
            since: now,
            frames: 0,
        }
    }
    pub fn begin(&mut self, now: Instant, limit: u32) -> bool {
        if limit == 0 {
            self.next = now;
            return true;
        }
        if now < self.next {
            return false;
        }
        let period = Duration::from_secs_f64(1. / limit as f64);
        // Track the scheduled presentation timeline. Skip missed slots after a stall.
        self.next += period;
        if self.next <= now {
            self.next = now + period;
        }
        true
    }
    pub fn presented(&mut self, now: Instant) -> bool {
        self.frames += 1;
        let elapsed = now - self.since;
        if elapsed >= Duration::from_secs(1) {
            self.fps = self.frames as f32 / elapsed.as_secs_f32();
            self.since = now;
            self.frames = 0;
            return true;
        }
        false
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_targets() {
        assert_eq!(Resolution::Window.dimensions(900, 1200), (900, 1200));
        assert_eq!(
            Resolution::Scale { percent: 75 }.dimensions(900, 1200),
            (675, 900)
        );
        assert_eq!(
            Resolution::Fixed {
                width: 1920,
                height: 1080
            }
            .dimensions(900, 1200),
            (1920, 1080)
        );
        assert_eq!(
            Resolution::Scale { percent: 200 }.dimensions(3840, 2160),
            (3840, 2160)
        );
    }
    #[test]
    fn deadlines_and_unlimited() {
        let start = Instant::now();
        for rate in [24, 30, 50, 60, 120, 240] {
            let mut clock = FrameClock::new(start);
            let n = (0..10000)
                .filter(|i| clock.begin(start + Duration::from_micros(i * 100), rate))
                .count();
            assert!(n.abs_diff(rate as usize) <= 1);
            assert!(clock.begin(start + Duration::from_secs(3), rate));
            assert!(!clock.begin(start + Duration::from_secs(3), rate));
        }
        let mut clock = FrameClock::new(start);
        assert!((0..1000).all(|_| clock.begin(start, 0)));
    }
}
