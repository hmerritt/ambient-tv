//! Ambient TV's Apple entry point. The runtime owns the native window and event loop.
#![cfg(any(target_os = "ios", target_os = "macos"))]
use ambient_application::{Ambient, Host};
use runtime_core::{
    apple::{self, Bitmap, Context, Renderer},
    Event, Wait,
};
use std::{
    fs,
    path::{Path, PathBuf},
};

#[derive(Clone)]
struct Apple {
    ctx: Context,
    cache: PathBuf,
    files: PathBuf,
}
fn config() -> &'static str {
    static CONFIG: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    CONFIG.get_or_init(|| {
        fs::read_to_string(apple::resources().join("config.json")).unwrap_or_default()
    })
}
impl Host for Apple {
    type Surface = Renderer;
    fn config(&self) -> String {
        config().to_owned()
    }
    fn cache_dir(&self) -> String {
        self.cache.to_string_lossy().into_owned()
    }
    fn data_dir(&self) -> String {
        self.files.to_string_lossy().into_owned()
    }
    fn clock(&self) -> String {
        self.ctx.clock()
    }
    fn location(&self) -> String {
        self.ctx.location()
    }
    fn allow_prefetch(&self) -> bool {
        self.ctx.unmetered()
    }
    fn interactive(&self) -> bool {
        true
    }
    fn scene_changed(&self, text: String, media: bool, _: bool) {
        self.ctx.scene_changed(text, media)
    }
    fn redraw(&self) {
        self.ctx.redraw()
    }
    fn photo(&self, path: &str, w: i32, h: i32) -> Option<Bitmap> {
        Bitmap::read(
            Path::new(path),
            if w.max(h) == 0 {
                4096
            } else {
                w.max(h).max(2048)
            },
        )
    }
    fn log(message: &str) {
        eprintln!("Ambient TV: {message}")
    }
}
struct Session(Ambient<Apple>);
impl apple::App for Session {
    fn event(&mut self, e: Event, now: u64) {
        self.0.event(e, now)
    }
    fn draw(&mut self, r: &mut Renderer, now: u64) -> Wait {
        self.0.draw(r, now)
    }
}
fn create(ctx: Context) -> Box<dyn apple::App> {
    let root = apple::library();
    let id = if cfg!(debug_assertions) {
        "com.hmerritt.ambient.tv.next"
    } else {
        "com.hmerritt.ambient.tv"
    };
    let cache = root.join("Caches").join(id);
    let files = root.join("Application Support").join(id);
    for path in [&cache, &files] {
        fs::create_dir_all(path).expect("Create playback directory");
    }
    Box::new(Session(Ambient::new(Apple { ctx, cache, files })))
}

#[no_mangle]
pub extern "C" fn ambient_main() {
    let cfg: data::Config = serde_json::from_str(config()).unwrap_or_default();
    apple::run(create, cfg.weather.iter().any(|key| !key.is_empty()));
}
