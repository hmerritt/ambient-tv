//! Display-independent slideshow timing and layout, in monotonic milliseconds.
use data::{Item, Weather};
use runtime_core::Rect;
pub const INITIAL_FADE: u64 = 500;
pub const FADE: u64 = 3000;
pub const TIMEOUT: u64 = 15000;
pub const NEVER: u64 = u64::MAX;
pub const CHEVRON: u64 = 1;
pub const WEATHER: u64 = 2;

pub fn fade(now: u64, start: u64, duration: u64) -> f32 {
    let t = (now.saturating_sub(start) as f32 / duration as f32).min(1.);
    // Animated.timing uses Easing.inOut(Easing.ease), cubic-bezier(.42,0,1,1).
    let x = 2. * t.min(1. - t);
    let (mut lo, mut hi) = (0., 1.);
    for _ in 0..14 {
        let u = (lo + hi) * 0.5;
        if 1.26 * u * (1. - u) * (1. - u) + u * u * (3. - 2. * u) < x {
            lo = u
        } else {
            hi = u
        }
    }
    let a = lo * lo * (3. - 2. * lo) * 0.5;
    if t < 0.5 {
        a
    } else {
        1. - a
    }
}
pub struct Timeline {
    pub rotate: u64,
    pub deadline: u64,
    pub overlay: u64,
    pub since: u64,
    pub finish: u64,
    // Keep the original curve when a skip moves the finish time forward.
    duration: u64,
    interval: u64,
    controls: u64,
    last_skip: Option<u64>,
    fading_title: bool,
}
impl Timeline {
    pub fn new(seconds: u64) -> Self {
        Self {
            rotate: 0,
            deadline: NEVER,
            overlay: NEVER,
            since: NEVER,
            finish: 0,
            duration: INITIAL_FADE,
            interval: if seconds == 0 {
                120000
            } else {
                seconds.clamp(1, 86400) * 1000
            },
            controls: NEVER,
            last_skip: None,
            fading_title: false,
        }
    }
    pub fn suspend(&mut self) {
        self.controls = NEVER;
        self.deadline = NEVER;
        // The host releases both backgrounds when it loses its surface.
        self.since = NEVER;
        self.fading_title = false;
        self.finish = 0;
        self.rotate = 0;
    }
    pub fn begin(&mut self, now: u64) {
        self.rotate = NEVER;
        self.deadline = now + TIMEOUT
    }
    pub fn show(&mut self, now: u64) {
        // The overlay starts once per session. Media can fade in again after a resume.
        self.fading_title = self.overlay == NEVER;
        if self.fading_title {
            self.overlay = now
        }
        self.duration = if self.since == NEVER {
            INITIAL_FADE
        } else {
            FADE
        };
        self.since = now;
        self.finish = now + self.duration;
        self.later(now);
    }
    pub fn later(&mut self, now: u64) {
        self.deadline = NEVER;
        self.rotate = now + self.interval
    }
    pub fn fail(&mut self, now: u64) {
        self.later(now);
        if self.overlay == NEVER {
            self.overlay = now;
            self.rotate = now + 5000;
        }
    }
    pub fn press(&mut self, now: u64) -> bool {
        if self.controls == NEVER || now >= self.controls + 8000 {
            self.controls = now;
            return false;
        }
        if self.last_skip.is_some_and(|t| now - t < 300) {
            self.last_skip = Some(now);
            self.rotate = now + 300;
            return false;
        }
        self.last_skip = Some(now);
        self.finish = self.finish.min(now + 150);
        self.rotate = now + 300;
        true
    }
    pub fn arrow(&self, now: u64) -> f32 {
        if self.controls == NEVER {
            return 0.;
        }
        fade(now, self.controls, 1000) - fade(now, self.controls + 8000, 1000)
    }
    pub fn blend(&self, now: u64) -> f32 {
        if now >= self.finish {
            return 1.;
        }
        if self.finish >= self.since + self.duration {
            return fade(now, self.since, self.duration);
        }
        let cut = self.finish.saturating_sub(150);
        let base = fade(cut, self.since, self.duration);
        base + (1. - base) * fade(now, cut, 150)
    }
    pub fn next(&self, now: u64) -> u64 {
        let mut next = self.deadline.min(self.rotate.max(self.finish));
        if now < self.finish
            || (self.since != NEVER && now < self.since + 4364)
            || (self.overlay != NEVER && now < self.overlay + FADE)
        {
            return now;
        }
        if self.controls != NEVER {
            let elapsed = now - self.controls;
            if elapsed < 1000 || (8000..9000).contains(&elapsed) {
                return now;
            }
            if elapsed < 8000 {
                next = next.min(self.controls + 8000)
            }
        }
        next
    }
}
pub fn capitalize(s: &str) -> String {
    let mut first = true;
    s.chars()
        .map(|ch| {
            let letter = if first {
                ch.to_uppercase().next().unwrap_or(ch)
            } else {
                ch
            };
            first = ch.is_whitespace();
            if matches!(letter, '\r' | '\n') {
                ' '
            } else {
                letter
            }
        })
        .collect()
}
pub struct Credits {
    pub title: String,
    pub by: String,
}
impl From<&Item> for Credits {
    fn from(i: &Item) -> Self {
        Self {
            title: capitalize(&i.description),
            by: if i.attribution.is_empty() {
                String::new()
            } else {
                format!("By {}", capitalize(&i.attribution))
            },
        }
    }
}
pub struct Overlay<'a> {
    pub screen: Rect,
    pub dp: f32,
    pub sp: f32,
    pub clock: &'a str,
    pub weather: Option<(&'a Weather, u64)>,
    pub credits: Option<&'a Credits>,
    pub title: &'a str,
}
impl Overlay<'_> {
    pub fn draw(&self, c: &mut impl runtime_core::Draw, t: &Timeline, now: u64) {
        let Rect(_, _, w, h) = self.screen;
        let (d, s) = (self.dp, self.sp);
        let white = 0xffffff;
        let loading = t.overlay == NEVER;
        if loading || (t.fading_title && now < t.finish) {
            c.text(
                self.title,
                15. * s,
                w,
                (w / 2., h / 2.),
                (0.5, 0.5),
                0x444444,
                if loading { 1. } else { 1. - t.blend(now) },
            );
        }
        if t.overlay == NEVER {
            return;
        }
        let alpha = fade(now, t.overlay, FADE);
        c.fill(Rect(0., h * 0.8, w, h * 0.2), 0, 0., 0.7 * alpha);
        let (cw, ch) = c.text(
            self.clock,
            45. * s,
            w,
            (w - 55. * d, h - 35. * d),
            (1., 1.),
            white,
            alpha * 0.9,
        );
        if let Some((weather, start)) = self.weather {
            let a = alpha * fade(now, start, 1000);
            let x = w - 108. * d - cw;
            let y = h - 26. * d - ch * 0.5;
            c.image(WEATHER, Rect(x, y - 14. * d, 28. * d, 28. * d), a);
            c.text(
                &format!("{}°", (weather.temp + 0.5).floor() as i32),
                20. * s,
                w,
                (x - 4. * d, y),
                (1., 0.5),
                white,
                a * 0.9,
            );
        }
        if let Some(credits) = self.credits {
            let a = fade(now, t.since + 1364, FADE) * alpha * 0.8;
            let (x, mut y) = (55. * d, h - 45. * d);
            if !credits.by.is_empty() {
                y -= c
                    .text(&credits.by, 10. * s, 350. * d, (x, y), (0., 1.), white, a)
                    .1
                    + 4. * d;
            }
            c.text(
                &credits.title,
                13. * s,
                350. * d,
                (x, y),
                (0., 1.),
                white,
                a,
            );
        }
        let a = t.arrow(now);
        if a > 0. {
            c.image(
                CHEVRON,
                Rect(w - 72.5 * d, h / 2. - 17.5 * d, 35. * d, 35. * d),
                a,
            );
        }
    }
}
