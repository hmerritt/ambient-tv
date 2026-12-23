use crate::android::Wake;
use jni::{
    objects::{JByteArray, JClass},
    JNIEnv,
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex, OnceLock},
};

/// Called on extractor threads. Cancel must be nonblocking and wake in-flight reads.
pub trait Source: Send + Sync {
    fn size(&self) -> Option<u64>;
    fn read_at(&self, position: u64, buf: &mut [u8]) -> Option<usize>;
    fn cancel(&self);
}
type Registry = Mutex<HashMap<i64, (Wake, Arc<dyn Source>)>>;
pub(super) static SIGNALS: OnceLock<Registry> = OnceLock::new();
fn lookup(token: i64) -> Option<Arc<dyn Source>> {
    SIGNALS.get()?.lock().ok()?.get(&token).map(|s| s.1.clone())
}
#[no_mangle]
pub extern "system" fn Java_dev_rustframe_media_RustSource_size(
    _: JNIEnv,
    _: JClass,
    token: i64,
) -> i64 {
    lookup(token)
        .and_then(|s| s.size())
        .and_then(|l| l.try_into().ok())
        .unwrap_or(-1)
}
#[no_mangle]
pub extern "system" fn Java_dev_rustframe_media_RustSource_read(
    env: JNIEnv,
    _: JClass,
    token: i64,
    at: i64,
    buffer: JByteArray,
    offset: i32,
    size: i32,
) -> i32 {
    if at < 0 || offset < 0 || size < 0 {
        return -1;
    }
    let Some(src) = lookup(token) else { return -1 };
    let mut data = vec![0; size.min(64 * 1024) as usize];
    let Some(n) = src.read_at(at as u64, &mut data) else {
        return -1;
    };
    if n > data.len() {
        return -1;
    }
    // JNI bytes are signed but bit-compatible. JNI copies the region synchronously.
    let bytes = unsafe { std::slice::from_raw_parts(data.as_ptr().cast(), n) };
    if env.set_byte_array_region(buffer, offset, bytes).is_err() {
        return -1;
    }
    n as i32
}
