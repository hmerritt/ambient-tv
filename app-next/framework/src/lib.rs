//! Platform-independent events, media interfaces and timing.
#[cfg(target_os = "android")]
pub mod android;
#[cfg(any(target_os = "ios", target_os = "macos"))]
pub mod apple;
pub mod backend;
#[cfg(all(target_os = "android", feature = "media-codec"))]
pub mod media;
#[cfg(any(test, all(target_os = "android", feature = "media-codec")))]
mod playback;
#[cfg(target_os = "android")]
pub mod render;
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    Active(bool),
    Tap { x: f32, y: f32 },
    Select,
    Key(i32),
    Resize,
    LowMemory,
    LocationChanged,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Wait {
    Idle,
    Frame,
    Until(u64),
    /// Skip this buffer swap. Wake on new input, an explicit redraw or the deadline.
    DeferUntil(u64),
}
impl Wait {
    pub fn timeout(self, now: u64) -> i32 {
        match self {
            Self::Idle => -1,
            Self::Frame => 0,
            Self::Until(t) | Self::DeferUntil(t) => {
                t.saturating_sub(now).min(i32::MAX as u64) as i32
            }
        }
    }
}

/// Budget per window, replenished only after actually presenting a frame.
/// A broken driver must not spin creating and destroying contexts forever.
#[cfg(any(test, target_os = "android"))]
#[derive(Default)]
struct SurfaceRetry {
    failures: usize,
    due: Option<u64>,
}
#[cfg(any(test, target_os = "android"))]
impl SurfaceRetry {
    fn failed(&mut self, now: u64) {
        self.due = [100, 500, 2000].get(self.failures).map(|delay| now + delay);
        self.failures += 1;
    }
    fn wait(&self, visible: bool) -> Wait {
        self.due.filter(|_| visible).map_or(Wait::Idle, Wait::Until)
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Rect(pub f32, pub f32, pub f32, pub f32);

/// Texture coordinates for a centered, aspect-preserving cover crop.
pub fn crop(w: f32, h: f32, dest: Rect) -> Rect {
    let scale = (dest.2 / w).max(dest.3 / h);
    let (u, v) = (dest.2 / (w * scale), dest.3 / (h * scale));
    Rect((1. - u) * 0.5, (1. - v) * 0.5, u, v)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn surface_retries_pause_when_hidden_and_eventually_stop() {
        let mut retry = SurfaceRetry::default();
        assert_eq!(retry.wait(true), Wait::Idle);
        for delay in [100, 500, 2000] {
            retry.failed(50);
            assert_eq!(retry.wait(false), Wait::Idle);
            assert_eq!(retry.wait(true).timeout(50), delay);
            assert_eq!(retry.wait(true).timeout(50 + delay as u64), 0);
        }
        retry.failed(1000);
        assert_eq!(retry.wait(true), Wait::Idle);
    }
    #[test]
    fn sleeps_and_deadlines() {
        assert_eq!(Wait::Idle.timeout(123), -1);
        assert_eq!(Wait::Until(500).timeout(420), 80);
        assert_eq!(Wait::Until(420).timeout(500), 0);
        assert_eq!(Wait::DeferUntil(500).timeout(420), 80);
        assert_eq!(Wait::DeferUntil(420).timeout(500), 0);
    }
    #[test]
    fn center_crop() {
        let dest = Rect(0., 0., 100., 100.);
        assert_eq!(crop(200., 100., dest), Rect(0.25, 0., 0.5, 1.));
        assert_eq!(crop(100., 200., dest), Rect(0., 0.25, 1., 0.5));
    }
}

/// Pixel-space drawing shared by the device and recording test targets.
pub trait Draw {
    fn fill(&mut self, r: Rect, color: u32, top: f32, bottom: f32);
    fn image(&mut self, id: u64, dest: Rect, alpha: f32);
    #[allow(clippy::too_many_arguments)]
    fn text(
        &mut self,
        value: &str,
        size: f32,
        limit: f32,
        pos: (f32, f32),
        anchor: (f32, f32),
        rgb: u32,
        alpha: f32,
    ) -> (f32, f32);
}
#[cfg(all(target_os = "android", feature = "vulkan"))]
pub mod vulkan;

#[cfg(any(test, all(target_os = "android", feature = "media-codec")))]
fn surface_uv(matrix: &mut [f32; 16]) {
    for i in 0..4 {
        matrix[12 + i] += matrix[4 + i];
        matrix[4 + i] = -matrix[4 + i];
    }
}

#[cfg(test)]
#[test]
fn texture_transform_preserves_producer_crop() {
    let mut m = [
        1., 0., 0., 0., 0., -0.75, 0., 0., 0., 0., 1., 0., 0., 0.875, 0., 1.,
    ];
    surface_uv(&mut m);
    assert_eq!(m[5], 0.75);
    assert_eq!(m[13], 0.125);
}
