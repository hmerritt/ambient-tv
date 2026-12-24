use std::time::Duration;

#[derive(Debug, PartialEq)]
pub(crate) enum Presentation {
    At(Duration),
    Skip,
}

/// Anchor the first decoded timestamp to monotonic time once. Every subsequent
/// deadline comes from the source timeline, including fractional and variable FPS.
#[derive(Default)]
pub(crate) struct PlaybackClock {
    origin: Option<Duration>,
    first_pts: Option<i64>,
    previous: Option<Duration>,
    interval: Duration,
    skipping_since: Option<Duration>,
}

impl PlaybackClock {
    pub fn schedule(&mut self, pts_us: i64, now: Duration) -> Option<Presentation> {
        let origin = *self.origin.get_or_insert(now);
        let first = *self.first_pts.get_or_insert(pts_us);
        let offset = Duration::from_micros(pts_us.saturating_sub(first).max(0) as u64);
        let deadline = origin + offset;
        if deadline > now + Duration::from_secs(15) {
            return None;
        }
        if let Some(previous) = self.previous {
            if offset <= previous {
                return Some(Presentation::Skip);
            }
            self.interval = offset - previous;
        }
        self.previous = Some(offset);

        // Give a late picture its entire frame interval. Discard stale
        // pictures while catching up, but keep making visible progress if
        // decoding itself stays slow. Neither case moves the clock.
        if now.saturating_sub(deadline) > self.interval
            && now - *self.skipping_since.get_or_insert(now) < self.interval
        {
            return Some(Presentation::Skip);
        }
        self.skipping_since = None;
        Some(Presentation::At(deadline))
    }

    pub fn rewind(&mut self, duration_us: i64) {
        if let (Some(origin), Some(last)) = (self.origin, self.previous.take()) {
            // The final frame can have a different duration in variable-rate video.
            let duration = Duration::from_micros(duration_us.max(0) as u64);
            let length = if duration > last && duration - last <= Duration::from_secs(15) {
                duration
            } else {
                last + self.interval
            };
            self.origin = Some(origin + length);
        }
        self.first_pts = None;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use Presentation::{At, Skip};

    fn us(value: u64) -> Duration {
        Duration::from_micros(value)
    }

    fn ms(value: u64) -> Duration {
        Duration::from_millis(value)
    }

    #[test]
    fn follows_variable_timestamps_without_accumulating_jitter() {
        let mut clock = PlaybackClock::default();
        assert_eq!(clock.schedule(500_000, ms(320)), Some(At(ms(320))));
        assert_eq!(clock.schedule(540_000, ms(363)), Some(At(ms(360))));
        assert_eq!(clock.schedule(573_367, ms(370)), Some(At(us(393_367))));
        assert_eq!(clock.schedule(20_000_000, ms(410)), None);
    }

    #[test]
    fn skips_stale_output_without_extending_playback() {
        let mut clock = PlaybackClock::default();
        assert_eq!(clock.schedule(0, ms(0)), Some(At(ms(0))));
        assert_eq!(clock.schedule(40_000, ms(125)), Some(Skip));
        assert_eq!(clock.schedule(80_000, ms(130)), Some(Skip));
        assert_eq!(clock.schedule(120_000, ms(135)), Some(At(ms(120))));
        assert_eq!(clock.schedule(160_000, ms(140)), Some(At(ms(160))));
        clock.rewind(0);
        assert_eq!(clock.schedule(0, ms(190)), Some(At(ms(200))));
    }

    #[test]
    fn sustained_decoder_lag_does_not_suppress_every_picture() {
        let mut clock = PlaybackClock::default();
        assert_eq!(clock.schedule(0, ms(0)), Some(At(ms(0))));
        assert_eq!(clock.schedule(40_000, ms(120)), Some(Skip));
        assert_eq!(clock.schedule(80_000, ms(165)), Some(At(ms(80))));
        assert_eq!(clock.schedule(120_000, ms(170)), Some(Skip));
        assert_eq!(clock.schedule(160_000, ms(175)), Some(At(ms(160))));
        assert_eq!(clock.schedule(200_000, ms(180)), Some(At(ms(200))));
    }

    #[test]
    fn preserves_source_rate_through_repeated_lateness() {
        for (rate, scale) in [
            (24_000, 1001),
            (24, 1),
            (25, 1),
            (30_000, 1001),
            (50, 1),
            (60_000, 1001),
            (60, 1),
            (120, 1),
        ] {
            let mut clock = PlaybackClock::default();
            for frame in 0..=600 {
                let pts = frame * 1_000_000 * scale / rate;
                let due = us(pts);
                let late = frame % 10 == 5;
                let now = if late {
                    due + us(750_000 * scale / rate)
                } else {
                    due
                };
                assert_eq!(clock.schedule(pts as i64, now), Some(At(due)));
            }
        }
    }

    #[test]
    fn loops_use_track_duration_and_ignore_regressing_timestamps() {
        let mut clock = PlaybackClock::default();
        for cycle in 0..3 {
            let start = ms(20 + 150 * cycle);
            assert_eq!(clock.schedule(8_000, start), Some(At(start)));
            assert_eq!(clock.schedule(48_000, start), Some(At(start + ms(40))));
            assert_eq!(clock.schedule(40_000, start), Some(Skip));
            assert_eq!(clock.schedule(78_000, start), Some(At(start + ms(70))));
            clock.rewind(150_000);
        }
    }
}
