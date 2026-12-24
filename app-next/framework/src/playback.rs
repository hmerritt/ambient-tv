use std::time::Duration;

/// Deadlines relative to the decoder's monotonic clock. There is no audio
/// track to catch up to after buffering, so resume at the source cadence.
#[derive(Default)]
pub(crate) struct PlaybackClock {
    previous_pts: Option<i64>,
    interval: Duration,
    deadline: Duration,
}

impl PlaybackClock {
    pub fn schedule(&mut self, pts_us: i64, now: Duration) -> Option<Duration> {
        if let Some(previous) = self.previous_pts.replace(pts_us) {
            self.interval = Duration::from_micros(pts_us.saturating_sub(previous).max(0) as u64);
        }
        self.deadline += self.interval;
        if self.deadline > now + Duration::from_secs(15) {
            return None;
        }
        // Preserve the absolute timeline across small scheduling delays. When
        // a frame is seriously late, avoid releasing the following frames in
        // a burst that SurfaceTexture would collapse into a single picture.
        if now.saturating_sub(self.deadline) > self.interval / 2 {
            self.deadline = now;
        }
        Some(self.deadline)
    }

    pub fn rewind(&mut self) {
        // Hold the last frame for one interval while PTS starts over.
        self.previous_pts = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn follows_variable_timestamps_without_accumulating_jitter() {
        let mut clock = PlaybackClock::default();
        let ms = Duration::from_millis;
        assert_eq!(clock.schedule(500_000, ms(320)), Some(ms(320)));
        assert_eq!(clock.schedule(540_000, ms(363)), Some(ms(360)));
        assert_eq!(
            clock.schedule(573_367, ms(370)),
            Some(Duration::from_micros(393_367))
        );
        assert_eq!(clock.schedule(20_000_000, ms(410)), None);
    }

    #[test]
    fn resumes_at_source_rate_after_stall_and_across_loop() {
        let mut clock = PlaybackClock::default();
        let ms = Duration::from_millis;
        assert_eq!(clock.schedule(0, ms(0)), Some(ms(0)));
        assert_eq!(clock.schedule(40_000, ms(125)), Some(ms(125)));
        assert_eq!(clock.schedule(80_000, ms(130)), Some(ms(165)));
        clock.rewind();
        assert_eq!(clock.schedule(0, ms(180)), Some(ms(205)));
        assert_eq!(clock.schedule(40_000, ms(209)), Some(ms(245)));
    }
}
