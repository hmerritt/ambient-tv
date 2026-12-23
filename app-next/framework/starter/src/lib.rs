#[cfg(target_os = "android")]
mod tile {
    use runtime_core::{
        android::{App, Context},
        render::Canvas,
        Event, Rect, Wait,
    };
    #[derive(Default)]
    struct Tile {
        count: u32,
    }
    impl App for Tile {
        fn event(&mut self, event: Event, _: u64) {
            if matches!(event, Event::Tap { .. } | Event::Select) {
                self.count += 1;
            }
        }
        fn draw(&mut self, c: &mut Canvas, _: u64) -> Wait {
            c.clear(0x111827);
            let w = c.width.min(c.height) * 0.49;
            let rect = Rect((c.width - w) * 0.5, (c.height - w) * 0.5, w, w);
            let rgb = if self.count.is_multiple_of(2) {
                0x11665b
            } else {
                0x99412d
            };
            c.fill(rect, rgb, 1.0, 1.0);
            c.text(
                &format!("Tiles  ·  {}", self.count),
                w * 0.135,
                0.,
                (c.width * 0.5, c.height * 0.5),
                (0.5, 0.5),
                0xffffff,
                1.,
            );
            Wait::Idle
        }
    }
    fn create(_: Context) -> Box<dyn App> {
        Box::new(Tile::default())
    }
    runtime_core::android_app!(create);
}
