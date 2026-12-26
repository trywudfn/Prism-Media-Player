//! Small, deterministic state machines for local playback and fullscreen chrome.
//! No player or window ownership; the controller applies the returned action.
use std::time::{Duration, Instant};

#[derive(Default, Debug)]
pub struct LoopRange {
    pub a: Option<i64>,
    pub b: Option<i64>,
    last_jump: Option<Instant>,
}

impl LoopRange {
    pub fn mark_a(&mut self, time: i64, duration: i64) -> Result<(), &'static str> {
        if duration < 750 || time < 0 || time > duration - 750 {
            return Err("Choose point A earlier in a seekable video.");
        }
        self.a = Some(time);
        self.b = None;
        self.last_jump = None;
        Ok(())
    }

    pub fn mark_b(&mut self, time: i64, duration: i64) -> Result<(), &'static str> {
        let a = self.a.ok_or("Set point A first.")?;
        if time < a.saturating_add(500) {
            return Err("Point B must be at least half a second after A.");
        }
        if duration < 750 || time > duration - 250 {
            return Err("Set B slightly before the end, or use Repeat for the entire file.");
        }
        self.b = Some(time);
        self.last_jump = None;
        Ok(())
    }

    /// At EOF, a delayed UI poll may have missed B. Restart only a still-valid range.
    pub fn restart_target(&self, duration: i64) -> Option<i64> {
        let (a, b) = (self.a?, self.b?);
        (duration >= 750 && a >= 0 && b >= a.saturating_add(500) && b <= duration - 250)
            .then_some(a)
    }

    pub fn clear(&mut self) {
        *self = Self::default();
    }

    pub fn target(&mut self, time: i64, duration: i64, playing: bool) -> Option<i64> {
        let (a, b) = (self.a?, self.b?);
        if !playing || time < 0 || duration <= 0 || b >= duration || b <= a {
            return None;
        }
        if time < b {
            self.last_jump = None;
            return None;
        }
        let now = Instant::now();
        if self
            .last_jump
            .is_some_and(|last| now.saturating_duration_since(last) < Duration::from_millis(900))
        {
            return None;
        }
        self.last_jump = Some(now);
        Some(a)
    }
}

/// Decoder time must actually reach the automatic seek's requested region.
pub fn resume_seek_confirmed(target: i64, time: i64, elapsed: Duration, rate: f32) -> bool {
    if target < 0 || time < 0 {
        return false;
    }
    let rate = if rate.is_finite() {
        rate.clamp(0.25, 3.0)
    } else {
        1.0
    };
    let upper = target
        .saturating_add((elapsed.as_millis().min(4000) as f32 * rate) as i64)
        .saturating_add(1500);
    time >= target.saturating_sub(1000) && time <= upper
}

/// Only hides the footer while a real video is playing fullscreen. Input
/// activity is tracked from the cursor position so a decoder child window
/// cannot swallow mouse-move notifications. A paused or nonvideo player is
/// always visible, as are controls being used by the viewer.
pub struct AutoHide {
    pub hidden: bool,
    last_position: Option<(i32, i32)>,
    last_activity: Instant,
    was_eligible: bool,
}

impl AutoHide {
    pub fn new() -> Self {
        Self {
            hidden: false,
            last_position: None,
            last_activity: Instant::now(),
            was_eligible: false,
        }
    }

    pub fn reveal(&mut self, now: Instant) -> bool {
        self.last_activity = now;
        let changed = self.hidden;
        self.hidden = false;
        changed
    }

    pub fn observe(
        &mut self,
        now: Instant,
        eligible: bool,
        cursor: Option<(i32, i32)>,
        inside: bool,
        keep_open: bool,
    ) -> bool {
        let moved = cursor.is_some() && self.last_position != cursor;
        self.last_position = cursor;
        let just_entered = eligible && !self.was_eligible;
        self.was_eligible = eligible;
        if !eligible || just_entered || keep_open || (inside && moved) {
            return self.reveal(now);
        }
        if !self.hidden
            && now.saturating_duration_since(self.last_activity) >= Duration::from_millis(2300)
        {
            self.hidden = true;
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn loop_rejects_bad_markers_and_retriggers_only_after_seek() {
        let mut r = LoopRange::default();
        assert!(r.mark_b(1000, 5000).is_err());
        assert!(r.mark_a(-1, 5000).is_err());
        assert!(r.mark_a(4500, 5000).is_err());
        r.mark_a(1000, 5000).unwrap();
        assert!(r.mark_b(1200, 5000).is_err());
        assert!(r.mark_b(5000, 5000).is_err());
        r.mark_b(2400, 5000).unwrap();
        assert_eq!(r.target(2399, 5000, true), None);
        assert_eq!(r.target(2400, 5000, false), None);
        assert_eq!(r.target(2400, 5000, true), Some(1000));
        assert_eq!(r.target(2420, 5000, true), None);
        assert_eq!(r.target(1000, 5000, true), None);
        assert_eq!(r.target(2400, 5000, true), Some(1000));
        r.clear();
        assert_eq!(r.target(3000, 5000, true), None);
    }
    #[test]
    fn loop_restart_requires_valid_interval_and_resume_needs_decoder_confirmation() {
        let mut r = LoopRange::default();
        assert_eq!(r.restart_target(5000), None);
        r.mark_a(1000, 5000).unwrap();
        r.mark_b(4700, 5000).unwrap();
        assert_eq!(r.restart_target(5000), Some(1000));
        assert_eq!(r.restart_target(4700), None);
        assert!(!resume_seek_confirmed(
            18000,
            200,
            Duration::from_millis(200),
            1.0
        ));
        assert!(resume_seek_confirmed(
            18000,
            17500,
            Duration::from_millis(200),
            1.0
        ));
        assert!(resume_seek_confirmed(
            18000,
            22000,
            Duration::from_secs(2),
            2.0
        ));
        assert!(!resume_seek_confirmed(
            18000,
            -1,
            Duration::from_secs(1),
            1.0
        ));
    }
    #[test]
    fn fullscreen_hides_only_after_idle_and_reveals_for_input() {
        let mut h = AutoHide::new();
        let now = Instant::now();
        let p = Some((10, 10));
        assert!(!h.observe(now, true, p, true, false));
        assert!(!h.observe(now + Duration::from_secs(2), true, p, true, false));
        assert!(h.observe(now + Duration::from_millis(2400), true, p, true, false));
        assert!(h.hidden);
        assert!(h.observe(
            now + Duration::from_secs(3),
            true,
            Some((11, 10)),
            true,
            false
        ));
        assert!(!h.hidden);
        assert!(!h.observe(
            now + Duration::from_secs(7),
            true,
            Some((11, 10)),
            true,
            true
        ));
        assert!(!h.hidden);
        assert!(h.observe(
            now + Duration::from_secs(10),
            true,
            Some((11, 10)),
            false,
            false
        ));
        assert!(h.observe(now + Duration::from_secs(11), false, None, false, false));
        assert!(!h.hidden);
        assert!(!h.observe(now + Duration::from_secs(20), true, None, false, false));
        assert!(!h.hidden);
    }
}
