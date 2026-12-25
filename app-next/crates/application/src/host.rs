use runtime_core::backend::Canvas;

/// Ambient-specific services. No UI objects should be stored in this handle.
pub trait Host: Clone + Send + Sync + 'static {
    type Surface: Canvas;
    fn config(&self) -> String;
    fn cache_dir(&self) -> String;
    fn data_dir(&self) -> String;
    fn clock(&self) -> String;
    fn location(&self) -> String;
    fn allow_prefetch(&self) -> bool;
    fn interactive(&self) -> bool;
    fn scene_changed(&self, description: String, has_media: bool, interactive_video: bool);
    fn redraw(&self);
    fn photo(&self, path: &str, w: i32, h: i32) -> Option<<Self::Surface as Canvas>::Photo>;
    fn log(message: &str);
}
