// SPDX-License-Identifier: MPL-2.0
//! Integrate discrete wheel input on the compositor clock. Smooth the
//! individual notches, so adding a notch never resets an in-flight curve.
use std::collections::VecDeque;
use std::time::{Duration, Instant};
use webrender_api::units::{DevicePoint, DeviceVector2D};

struct Impulse {
    distance: DeviceVector2D,
    age: f32,
    fraction: f32,
}

#[derive(Default)]
pub(crate) struct WheelMotion {
    pub(crate) point: DevicePoint,
    impulses: VecDeque<Impulse>,
    analog: bool,
    deadline: Option<Instant>,
    previous: Option<Instant>,
}

impl WheelMotion {
    pub(crate) fn stop(&mut self) {
        self.impulses.clear();
        self.previous = None;
        self.deadline = None;
    }

    pub(crate) fn push(&mut self, delta: DeviceVector2D, point: DevicePoint, analog: bool) {
        if !delta.x.is_finite() || !delta.y.is_finite() || delta == DeviceVector2D::zero() {
            return;
        }
        if self.analog != analog
            || (point - self.point).square_length() > 32.0 * 32.0
            || self
                .impulses
                .back()
                .is_some_and(|i| i.distance.dot(delta) <= 0.0)
        {
            self.stop();
        }
        self.point = point;
        self.analog = analog;
        // One entry per frame, including bursts from high-resolution mice.
        if let Some(last) = self.impulses.back_mut()
            && last.age == 0.0
        {
            last.distance += delta;
            return;
        }
        self.impulses.push_back(Impulse {
            distance: delta,
            age: 0.0,
            fraction: 0.0,
        });
    }

    pub(crate) fn active(&self) -> bool {
        !self.impulses.is_empty()
    }
    pub(crate) fn deadline(&self) -> Option<Instant> {
        self.deadline
    }

    // Return the displacement since the last sample, never a new absolute
    // scroll position. A delayed paint must not consume an entire flick.
    pub(crate) fn sample(
        &mut self,
        now: Instant,
        interval: Duration,
        smooth: bool,
    ) -> DeviceVector2D {
        if !self.active() || (smooth && self.deadline.is_some_and(|due| now < due)) {
            return DeviceVector2D::zero();
        }
        let dt = self
            .previous
            .map_or(interval, |t| now.saturating_duration_since(t));
        // An FPS limit is a ceiling, not the speed of the display. Count
        // ordinary 30–60 Hz frame times even at 480 FPS. Only clip stalls
        // that would skip a substantial part of the whole gesture at once.
        let max_dt = interval.max(Duration::from_millis(34));
        let dt = dt.min(max_dt).as_secs_f32();
        let mut delta = DeviceVector2D::zero();
        let duration = if self.analog { 0.192 } else { 0.152 };
        for i in &mut self.impulses {
            // New notches get one frame of travel immediately, regardless
            // of how late the previous frame was.
            i.age += if i.age == 0.0 {
                interval.as_secs_f32()
            } else {
                dt
            };
            let t = (i.age / duration).min(1.0);
            let fraction = if !smooth || t >= 1.0 {
                1.0
            } else if self.analog {
                // Longer glide, zero velocity at either end.
                t * t * (3.0 - 2.0 * t)
            } else {
                // Hermite easing with a nonzero initial slope for a prompt response.
                t * (0.72 + t * (1.56 - 1.28 * t))
            };
            delta += i.distance * (fraction - i.fraction);
            i.fraction = fraction;
        }
        while self.impulses.front().is_some_and(|i| i.fraction >= 1.0) {
            self.impulses.pop_front();
        }
        if self.active() {
            self.previous = Some(now);
            let next = self.deadline.unwrap_or(now) + interval;
            // Absorb small timer jitter. Never replay missed frames in a burst.
            self.deadline = Some(if next < now + interval / 2 {
                now + interval
            } else {
                next
            });
        } else {
            self.stop();
        }
        delta
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    const STEP: f32 = 76.0;
    #[test]
    fn exact_distance_under_bursts_and_jitter() {
        for analog in [false, true] {
            for rate in [20, 30, 60, 90, 120, 240, 480] {
                let mut m = WheelMotion::default();
                let interval = Duration::from_secs_f64(1.0 / rate as f64);
                let mut now = Instant::now();
                let mut sum = 0.0;
                for n in 0..160 {
                    if n < 12 {
                        for _ in 0..2 {
                            m.push(DeviceVector2D::new(0.0, STEP), DevicePoint::zero(), analog);
                        }
                    }
                    let step = m.sample(now, interval, true);
                    assert!(step.y >= 0.0 && step.x == 0.0);
                    sum += step.y;
                    assert_eq!(m.sample(now, interval, true), DeviceVector2D::zero());
                    now += if n == 3 {
                        Duration::from_millis(85)
                    } else {
                        interval + Duration::from_millis(n % 3)
                    };
                }
                assert!((sum - STEP * 24.0).abs() < 0.01);
                assert!(!m.active() && m.deadline().is_none());
            }
        }
    }
    #[test]
    fn high_fps_limit_does_not_slow_down_a_busy_display() {
        for analog in [false, true] {
            for hz in [60, 120, 240, 480] {
                let interval = Duration::from_nanos(1_000_000_000 / hz);
                for frame_ms in [17, 25, 33] {
                    let mut motion = WheelMotion::default();
                    motion.push(DeviceVector2D::new(0.0, STEP), DevicePoint::zero(), analog);
                    let start = Instant::now();
                    let mut now = start;
                    let mut sum = 0.0;
                    while motion.active() {
                        assert!(now - start <= Duration::from_millis(225));
                        sum += motion.sample(now, interval, true).y;
                        now += Duration::from_millis(frame_ms);
                    }
                    assert!((sum - STEP).abs() < 0.01);
                }
            }
        }
    }

    #[test]
    fn reversal_and_endpoints() {
        let mut m = WheelMotion::default();
        let now = Instant::now();
        let interval = Duration::from_micros(16667);
        let delta = DeviceVector2D::new(0.0, STEP);
        m.push(delta, DevicePoint::zero(), false);
        let first = m.sample(now, interval, true);
        assert!((4.0..10.0).contains(&first.y));
        m.push(-delta, DevicePoint::zero(), false);
        assert_eq!(m.sample(now, interval, true), -first);
        assert_eq!(m.sample(now, interval, false), first - delta);
        assert!(!m.active());
        m.push(delta, DevicePoint::zero(), true);
        m.stop();
        assert_eq!(m.sample(now, interval, true), DeviceVector2D::zero());
    }
}
