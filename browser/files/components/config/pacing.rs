// SPDX-License-Identifier: MPL-2.0
//! The desktop shell selects a budget on startup. Headless Servo keeps
//! its normal animation cadence. This never changes JS time or media clocks.
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{OnceLock, atomic::AtomicU64};
use std::time::{Duration, Instant};

static START: OnceLock<Instant> = OnceLock::new();
static BOOST_UNTIL_MS: AtomicU64 = AtomicU64::new(0);

fn now_ms() -> u64 {
    START.get_or_init(Instant::now).elapsed().as_millis() as u64
}

// A short boost protects interactive pages and playing video from the
// unattended animation budget. It expires without a watchdog or polling.
pub fn boost() {
    BOOST_UNTIL_MS.store(now_ms() + 400, Ordering::Relaxed);
}

pub fn boosted() -> bool {
    now_ms() < BOOST_UNTIL_MS.load(Ordering::Relaxed)
}

static MANUAL: AtomicU32 = AtomicU32::new(0);

pub fn set_limit(fps: u16) -> u16 {
    let limit = if fps == 0 { 0 } else { fps.clamp(20, 480) };
    MANUAL.store(u32::from(limit), Ordering::Relaxed);
    limit
}

static INTERACTIVE: AtomicU32 = AtomicU32::new(60);
static ANIMATION: AtomicU32 = AtomicU32::new(125);

pub fn configure(display_millihertz: Option<u32>, input_limit: u32, animation_limit: u32) {
    // Windows reports 0 or 1 Hz on some virtual monitors.
    let screen = display_millihertz
        .map(|n| n.saturating_add(500) / 1000)
        .filter(|hz| (30..=500).contains(hz))
        .unwrap_or(60);
    let hz = screen.min(input_limit.max(1));
    INTERACTIVE.store(hz, Ordering::Relaxed);
    ANIMATION.store(hz.min(animation_limit.max(1)), Ordering::Relaxed);
}

pub fn interval(interactive: bool) -> Duration {
    let manual = MANUAL.load(Ordering::Relaxed);
    if manual != 0 {
        return Duration::from_nanos(1_000_000_000 / u64::from(manual));
    }
    let hz = if interactive {
        &INTERACTIVE
    } else {
        &ANIMATION
    };
    Duration::from_nanos(1_000_000_000 / u64::from(hz.load(Ordering::Relaxed)))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn respects_display_and_input_override() {
        configure(Some(59_940), 120, 90);
        assert_eq!(interval(false), interval(true));
        configure(Some(1000), 60, 20);
        assert_eq!(interval(false), Duration::from_millis(50));
        assert_eq!(interval(true).as_micros(), 16666);
        configure(Some(144_000), 120, 60);
        assert_eq!(interval(true).as_micros(), 8333);
        assert_eq!(set_limit(999), 480);
        assert_eq!(interval(true), Duration::from_nanos(2_083_333));
        assert_eq!(interval(false), interval(true));
        assert_eq!(set_limit(1), 20);
        set_limit(0);
        assert_eq!(interval(true).as_micros(), 8333);
    }
}
