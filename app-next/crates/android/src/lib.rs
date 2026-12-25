#![cfg(target_os = "android")]
use ambient_application::{Ambient, Host};
use runtime_core::{
    android::{self, jni::objects::GlobalRef, App, Context},
    render::Canvas,
    Event, Wait,
};

#[derive(Clone)]
struct Android(Context);

impl Host for Android {
    type Surface = Canvas;
    fn config(&self) -> String {
        self.0.string("config")
    }
    fn cache_dir(&self) -> String {
        self.0.string("cacheDir")
    }
    fn data_dir(&self) -> String {
        self.0.string("dataDir")
    }
    fn clock(&self) -> String {
        self.0.string("clock")
    }
    fn location(&self) -> String {
        self.0.string("location")
    }
    fn allow_prefetch(&self) -> bool {
        self.0.string("prefetchPolicy") == "allow"
    }
    fn interactive(&self) -> bool {
        !self.0.dream
    }
    fn redraw(&self) {
        self.0.wake.redraw()
    }
    fn photo(&self, path: &str, w: i32, h: i32) -> Option<GlobalRef> {
        self.0.photo(path, w, h)
    }
    fn log(message: &str) {
        android::log(message)
    }
    fn scene_changed(&self, description: String, has_media: bool, playing: bool) {
        self.0.with_env(|e| {
            let text = e.new_string(description)?;
            e.call_method(
                &self.0.host,
                "sceneChanged",
                "(Ljava/lang/String;ZZ)V",
                &[(&text).into(), has_media.into(), playing.into()],
            )?
            .v()
        });
    }
}
struct Session(Ambient<Android>);
impl App for Session {
    fn event(&mut self, e: Event, now: u64) {
        self.0.event(e, now)
    }
    fn draw(&mut self, c: &mut Canvas, now: u64) -> Wait {
        self.0.draw(c, now)
    }
}
fn create(ctx: Context) -> Box<dyn App> {
    Box::new(Session(Ambient::new(Android(ctx))))
}
runtime_core::android_app!(create);
