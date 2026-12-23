use runtime_core::{Draw, Rect};
use scene::*;
#[test]
fn deadline_retry_then_interval() {
    let mut t = Timeline::new(120);
    t.begin(10);
    assert_eq!(t.next(300), 15010);
    t.fail(15010);
    assert_eq!(t.next(19000), 20010);
    t.begin(20010);
    t.fail(21000);
    assert_eq!(t.next(21000), 141000);
}
#[test]
fn fades_are_symmetric() {
    assert_eq!(fade(0, 100, 3000), 0.);
    assert!((fade(1600, 100, 3000) - 0.5).abs() < 0.001);
    assert_eq!(fade(3100, 100, 3000), 1.);
    for t in (0..3000).step_by(31) {
        assert!((fade(t, 0, 3000) + fade(3000 - t, 0, 3000) - 1.).abs() < 0.001)
    }
}
#[test]
fn remote_skip_and_sleep() {
    let mut t = Timeline::new(120);
    t.show(0);
    assert_eq!(t.next(5000), 120000);
    assert!(!t.press(6000));
    assert_eq!(t.arrow(7000), 1.);
    assert_eq!(t.next(8000), 14000);
    assert!(t.press(8900));
    assert!(!t.press(9120));
    assert_eq!(t.arrow(15000), 0.);
    assert!(!t.press(15100));
}
#[test]
fn skip_during_blend() {
    let mut t = Timeline::new(120);
    t.show(0);
    t.press(500);
    let before = t.blend(800);
    assert!(t.press(800));
    assert_eq!(t.blend(800), before);
    assert_eq!(t.finish, 950);
    assert_eq!(t.blend(950), 1.);
    t.suspend();
    assert_eq!(t.arrow(980), 0.);
    assert_eq!(t.deadline, NEVER);
}
#[derive(Default)]
struct Recording {
    labels: Vec<(String, f32, (f32, f32))>,
    images: Vec<Rect>,
    fills: Vec<Rect>,
}
impl Draw for Recording {
    fn fill(&mut self, r: Rect, _: u32, _: f32, _: f32) {
        self.fills.push(r)
    }
    fn image(&mut self, _: u64, r: Rect, _: f32) {
        self.images.push(r)
    }
    fn text(
        &mut self,
        v: &str,
        s: f32,
        _: f32,
        pos: (f32, f32),
        _: (f32, f32),
        _: u32,
        _: f32,
    ) -> (f32, f32) {
        self.labels.push((v.to_string(), s, pos));
        (100., s)
    }
}
#[test]
fn tv_layout() {
    let mut t = Timeline::new(120);
    let mut rec = Recording::default();
    let credit = Credits::from(&data::Item {
        description: "test title".into(),
        attribution: "a name".into(),
        ..Default::default()
    });
    let mut view = Overlay {
        screen: Rect(0., 0., 1920., 1080.),
        dp: 2.,
        sp: 2.,
        clock: "12:45",
        weather: None,
        credits: None,
        title: "Ambient TV",
        fallback: false,
    };
    view.draw(&mut rec, &t, 0);
    assert_eq!(rec.labels[0], ("Ambient TV".into(), 30., (960., 540.)));
    t.show(10);
    t.press(3000);
    view.credits = Some(&credit);
    view.draw(&mut rec, &t, 5000);
    assert_eq!(rec.labels[1], ("12:45".into(), 90., (1810., 1010.)));
    assert_eq!(rec.labels[2], ("By A Name".into(), 20., (110., 990.)));
    assert_eq!(rec.labels[3], ("Test Title".into(), 26., (110., 962.)));
    assert_eq!(rec.images[0], Rect(1775., 505., 70., 70.));
    assert_eq!(rec.fills[0], Rect(0., 864., 1920., 216.));
}
