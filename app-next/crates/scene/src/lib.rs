//! Display-independent slideshow timing and layout, in monotonic milliseconds.
use data::{Item, Weather};
use runtime_core::Rect;
use std::collections::{HashMap, HashSet};
pub const FADE: u64 = 3000;
pub const TIMEOUT: u64 = 15000;
pub const NEVER: u64 = u64::MAX;
pub const CHEVRON: u64 = 1;
pub const WEATHER: u64 = 2;

/// One session's failed URLs. Keep the retry budget separate from the cooldown:
/// a bad link must not become the only unseen item on every rotation.
#[derive(Default)]
pub struct Recovery {
    failed: HashMap<String, u64>,
    attempts: usize,
}
impl Recovery {
    pub fn begin_rotation(&mut self, now: u64) {
        self.failed.retain(|_, until| *until > now);
        self.attempts = 0;
    }
    pub fn exclude(&mut self, link: &str, now: u64) {
        self.failed.insert(link.to_owned(), now + 300_000);
        self.attempts += 1;
    }
    pub fn excluded(&self) -> HashSet<String> {
        self.failed.keys().cloned().collect()
    }
    pub fn available(&self, item: &Item) -> bool {
        !self.failed.contains_key(&item.link)
    }
    pub fn can_retry(&self, items: &[Item], current: Option<&Item>) -> bool {
        self.attempts < 4
            && items
                .iter()
                .any(|i| self.available(i) && current.is_none_or(|c| i.link != c.link))
    }
    /// If nothing works, the normal retry timer must still be able to recover
    /// after an outage, including on a one-item feed.
    pub fn retry_if_exhausted(&mut self, items: &[Item]) {
        if !items.iter().any(|i| self.available(i)) {
            self.failed.clear();
        }
    }
}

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
    interval: u64,
    controls: u64,
    last_skip: Option<u64>,
}
impl Timeline {
    pub fn new(seconds: u64) -> Self {
        Self {
            rotate: 0,
            deadline: NEVER,
            overlay: NEVER,
            since: NEVER,
            finish: 0,
            interval: if seconds == 0 {
                120000
            } else {
                seconds.clamp(1, 86400) * 1000
            },
            controls: NEVER,
            last_skip: None,
        }
    }
    pub fn suspend(&mut self) {
        self.controls = NEVER;
        self.deadline = NEVER;
        // A window replacement during a cold outage must not consume the
        // short retry before the new surface has shown anything.
        if self.since == NEVER {
            self.overlay = NEVER;
        }
        // The host releases both backgrounds when it loses its surface.
        self.since = NEVER;
        self.finish = 0;
        self.rotate = 0;
    }
    pub fn begin(&mut self, now: u64) {
        self.rotate = NEVER;
        self.deadline = now + TIMEOUT
    }
    /// Startup can prefetch before the launcher has window focus. The first
    /// visible frame gets a full deadline even after a long permission dialog.
    pub fn activate(&mut self, now: u64) {
        if self.deadline != NEVER {
            self.deadline = now + TIMEOUT;
        }
    }
    pub fn show(&mut self, now: u64) {
        // Only crossfade when the previous background is still on the surface.
        self.finish = if self.since == NEVER { now } else { now + FADE };
        if self.overlay == NEVER {
            self.overlay = now
        }
        self.since = now;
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
        if self.finish >= self.since + FADE {
            return fade(now, self.since, FADE);
        }
        let cut = self.finish.saturating_sub(150);
        let base = fade(cut, self.since, FADE);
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
    pub title: Option<&'a str>,
}
impl Overlay<'_> {
    pub fn draw(&self, c: &mut impl runtime_core::Draw, t: &Timeline, now: u64) {
        self.draw_in(c, t, now, self.screen);
    }

    /// Media and the contrast gradient are edge-to-edge. Labels respect cutouts.
    pub fn draw_in(&self, c: &mut impl runtime_core::Draw, t: &Timeline, now: u64, safe: Rect) {
        let Rect(left, top, w, h) = safe;
        let right = left + w;
        let bottom = top + h;
        let (d, s) = (self.dp, self.sp);
        let white = 0xffffff;
        if t.overlay == NEVER {
            let Some(title) = self.title else { return };
            c.text(
                title,
                15. * s,
                w,
                (left + w / 2., top + h / 2.),
                (0.5, 0.5),
                0x444444,
                1.,
            );
            return;
        }
        // Avoid rasterizing and uploading invisible labels on the first frame.
        if now == t.overlay {
            return;
        }
        let alpha = fade(now, t.overlay, FADE);
        let stacked = w < 600. * d;
        let inset = if stacked { 20. * d } else { 55. * d };
        let baseline = bottom - if stacked { 78. * d } else { 35. * d };
        let Rect(_, _, sw, sh) = self.screen;
        let shade = if stacked {
            (sh * 0.28).max(160. * d + (sh - bottom)).min(sh)
        } else {
            (sh * 0.2).max(108. * d + (sh - bottom)).min(sh)
        };
        c.fill(Rect(0., sh - shade, sw, shade), 0, 0., 0.7 * alpha);
        let (cw, ch) = c.text(
            self.clock,
            45. * s,
            w,
            (right - inset, baseline),
            (1., 1.),
            white,
            alpha * 0.9,
        );
        if let Some((weather, start)) = self.weather {
            let a = alpha * fade(now, start, 1000);
            let x = right - inset - 53. * d - cw;
            let y = baseline + 9. * d - ch * 0.5;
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
        if let Some(credits) = self.credits.filter(|_| now > t.since + 1364) {
            let a = fade(now, t.since + 1364, FADE) * alpha * 0.8;
            let (x, mut y) = (
                left + inset,
                bottom - if stacked { 18. * d } else { 45. * d },
            );
            let limit = if stacked {
                w - 2. * inset
            } else {
                (w - 2. * inset - cw - 150. * d).clamp(60. * d, 350. * d)
            };
            if !credits.by.is_empty() {
                y -= c
                    .text(&credits.by, 10. * s, limit, (x, y), (0., 1.), white, a)
                    .1
                    + 4. * d;
            }
            c.text(&credits.title, 13. * s, limit, (x, y), (0., 1.), white, a);
        }
        let a = t.arrow(now);
        if a > 0. {
            c.image(
                CHEVRON,
                Rect(
                    right - inset - 17.5 * d,
                    top + h / 2. - 17.5 * d,
                    35. * d,
                    35. * d,
                ),
                a,
            );
        }
    }
}
