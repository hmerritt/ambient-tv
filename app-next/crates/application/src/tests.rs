use super::*;
use runtime_core::{backend::Release, Rect};
use std::{
    path::PathBuf,
    sync::{atomic::AtomicBool, Arc},
};

struct Directory(PathBuf);
impl Drop for Directory {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}
#[derive(Clone)]
struct TestHost(Arc<Directory>);
impl Host for TestHost {
    type Surface = Screen;
    fn config(&self) -> String {
        "{}".into()
    }
    fn cache_dir(&self) -> String {
        self.0 .0.to_string_lossy().into_owned()
    }
    fn data_dir(&self) -> String {
        self.cache_dir()
    }
    fn clock(&self) -> String {
        "12:00".into()
    }
    fn location(&self) -> String {
        String::new()
    }
    fn allow_prefetch(&self) -> bool {
        false
    }
    fn interactive(&self) -> bool {
        true
    }
    fn scene_changed(&self, _: String, _: bool, _: bool) {}
    fn redraw(&self) {}
    fn photo(&self, _: &str, _: i32, _: i32) -> Option<()> {
        None
    }
    fn log(_: &str) {}
}

#[derive(Default)]
struct Screen {
    ready: bool,
    removed: Vec<u64>,
    frozen: Option<u64>,
}
impl Draw for Screen {
    fn fill(&mut self, _: Rect, _: u32, _: f32, _: f32) {}
    fn image(&mut self, _: u64, _: Rect, _: f32) {}
    fn text(
        &mut self,
        _: &str,
        _: f32,
        _: f32,
        _: (f32, f32),
        _: (f32, f32),
        _: u32,
        _: f32,
    ) -> (f32, f32) {
        (0., 0.)
    }
}
impl Canvas for Screen {
    type Photo = ();
    fn screen(&self) -> Rect {
        Rect(0., 0., 320., 640.)
    }
    fn scale(&self) -> (f32, f32) {
        (1., 1.)
    }
    fn clear(&mut self, _: u32) {}
    fn icon(&mut self, _: u64, _: &str) {}
    fn upload(&mut self, _: u64, _: ()) -> bool {
        panic!("stale photo uploaded")
    }
    fn remove(&mut self, id: u64) {
        self.removed.push(id);
    }
    fn play(
        &mut self,
        _: u64,
        _: Arc<dyn runtime_core::backend::Source>,
        after: Option<Release>,
    ) -> bool {
        assert_eq!(after.is_some(), self.frozen.is_some());
        true
    }
    fn video_status(&mut self, _: u64) -> Status {
        if self.ready {
            Status::Playing
        } else {
            Status::Waiting
        }
    }
    fn freeze(&mut self, id: u64) -> Option<Release> {
        self.frozen = Some(id);
        Some(Arc::new(AtomicBool::new(true)))
    }
}

fn item(name: &str) -> Item {
    Item {
        link: format!("https://example.invalid/{name}"),
        description: String::new(),
        attribution: String::new(),
    }
}
fn session(name: &str) -> Ambient<TestHost> {
    let dir = std::env::temp_dir().join(format!("ambient-{}-{}", std::process::id(), name));
    std::fs::create_dir(&dir).unwrap();
    let mut app = Ambient::new(TestHost(Arc::new(Directory(dir))));
    app.cancel();
    app.current = Some(Layer::new(8, item(name)));
    app.time.show(1);
    app.time.begin(2);
    app
}

#[test]
fn transition_waits_for_first_frame_then_retires_previous_image() {
    let mut app = session("first.jpg");
    let mut screen = Screen::default();
    app.selected(&mut screen, 2, Some(item("next.mp4")), None);
    app.update(&mut screen, 10);
    assert_eq!(app.current.as_ref().unwrap().id, 8);
    assert!(app.pending.is_some());
    screen.ready = true;
    app.update(&mut screen, 20);
    assert!(app.current.as_ref().unwrap().live);
    assert_eq!(app.old.as_ref().unwrap().id, 8);
    assert_eq!(app.time.finish, 3020);
    app.update(&mut screen, 3020);
    assert_eq!(screen.removed, [8]);
    runtime().block_on(app.prefetch.take().unwrap()).unwrap();
}

#[test]
fn skip_discards_late_results_and_suspend_remembers_the_visible_item() {
    let mut app = session("visible.jpg");
    let mut screen = Screen::default();
    let stale = app.next;
    app.selected(&mut screen, 2, Some(item("pending.mp4")), None);
    app.event(Event::Select, 100);
    assert_eq!(app.next, stale);
    app.event(Event::Select, 200);
    app.tx
        .send(ResultMsg::Selected(
            stale,
            vec![],
            Some(item("late.jpg")),
            Some(()),
        ))
        .unwrap();
    app.update(&mut screen, 210);
    assert!(app.pending.is_none());
    assert_eq!(screen.removed, [stale]);
    app.event(Event::Active(false), 220);
    assert!(app.current.is_none());
    assert_eq!(app.resume.as_ref().unwrap().link, item("visible.jpg").link);
    assert!(!app.skip_requested);
    assert_eq!(app.time.rotate, 0);
}

#[test]
fn one_decoder_holds_the_image_and_restores_without_a_second_view() {
    let mut app = session("held.mp4");
    let mut screen = Screen::default();
    app.single = true;
    app.selected(&mut screen, 2, Some(item("held.mp4")), None);
    assert_eq!(screen.frozen, Some(8));
    assert!(!app.current.as_ref().unwrap().live);
    screen.ready = true;
    app.update(&mut screen, 30);
    assert!(app.current.as_ref().unwrap().live);
    assert_eq!(app.time.finish, 30);
    assert!(app.prefetch.is_none());
    app.update(&mut screen, 31);
    assert_eq!(screen.removed, [8]);
}
