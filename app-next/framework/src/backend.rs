//! Platform boundary. Native media objects stay with their owning canvas.
//! Only the decoded photo and a worker-safe host handle cross threads.
use crate::{Draw, Rect};
use std::sync::{atomic::AtomicBool, Arc};

pub type Release = Arc<AtomicBool>;

/// Reads can block on an extractor worker. Cancellation must wake them.
pub trait Source: Send + Sync {
    fn size(&self) -> Option<u64>;
    fn read_at(&self, position: u64, buf: &mut [u8]) -> Option<usize>;
    fn cancel(&self);
}

#[derive(PartialEq, Eq, Debug)]
pub enum Status {
    Waiting,
    Playing,
    CodecUnavailable,
    Failed,
}

pub trait Canvas: Draw {
    type Photo: Send + 'static;
    fn screen(&self) -> Rect;
    fn safe_area(&self) -> Rect {
        self.screen()
    }
    fn scale(&self) -> (f32, f32);
    fn clear(&mut self, rgb: u32);
    fn icon(&mut self, id: u64, path: &str);
    fn upload(&mut self, id: u64, photo: Self::Photo) -> bool;
    fn remove(&mut self, id: u64);
    fn play(&mut self, id: u64, source: Arc<dyn Source>, after: Option<Release>) -> bool;
    fn video_status(&mut self, id: u64) -> Status;
    /// Preserve the currently drawn video and signal when the decoder is free.
    fn freeze(&mut self, id: u64) -> Option<Release>;
}
