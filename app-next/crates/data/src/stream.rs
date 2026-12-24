//! Bounded compressed video cache. Seek requests do not require a full download.
use super::{digest, runtime, Temp};
use bytes::Bytes;
use reqwest::header::{CONTENT_RANGE, RANGE};
use std::{
    collections::HashSet,
    fs,
    io::{self, Read},
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};
use tokio::sync::{mpsc, watch};
const PAGE: u64 = 256 * 1024;
const BATCH: usize = 4;
const AHEAD: usize = 2 * BATCH;
const LIMIT: u64 = 128 * 1024 * 1024;
const HEAD_PAGES: u64 = 16;
const TAIL_PAGES: u64 = 4;
static WRITER: Mutex<()> = Mutex::new(());

#[derive(Default)]
pub(super) struct VideoCache {
    playback: tokio::sync::RwLock<()>,
    // Keep the next 20 pages within the same budget while a long clip plays.
    prepared: Mutex<HashSet<PathBuf>>,
}
impl VideoCache {
    pub(super) fn clear_prepared(&self) {
        self.prepared.lock().unwrap().clear();
    }
}
struct Page {
    start: u64,
    bytes: Vec<u8>,
    length: Option<u64>,
}
pub struct Stream {
    video: Arc<Video>,
    cursor: Mutex<Cursor>,
}
#[derive(Default)]
struct Cursor {
    current: Option<Page>,
    ahead: Option<mpsc::Receiver<Page>>,
    // MP4 extractors commonly jump to a trailing moov atom and back before playback.
    tail: Option<Page>,
}
struct Video {
    dir: PathBuf,
    url: String,
    key: String,
    stop: watch::Sender<bool>,
    cache: Arc<VideoCache>,
}
impl super::Store {
    fn video(&self, url: &str) -> Video {
        Video {
            dir: self.cache.join("video"),
            url: url.to_string(),
            key: digest(url),
            stop: watch::channel(false).0,
            cache: self.video_cache.clone(),
        }
    }
    pub fn stream(&self, url: &str) -> Stream {
        Stream {
            video: Arc::new(self.video(url)),
            cursor: Mutex::default(),
        }
    }

    pub(super) fn video_ready(&self, url: &str) -> bool {
        self.video(url).ready()
    }

    // Only foreground video reads hold a guard during I/O. Speculative transfers
    // wait for a gap and release the guard before touching the network.
    pub(super) async fn yield_to_playback(&self) {
        drop(self.video_cache.playback.write().await);
    }

    pub(super) async fn prefetch_video(&self, url: &str) -> Option<()> {
        let video = Arc::new(self.video(url));
        let mut prepared = HashSet::new();
        let mut body: Option<Download> = None;
        let mut length = None;
        let mut sequential = false;
        for index in 0..HEAD_PAGES + TAIL_PAGES {
            let start = offset(index, length, sequential)?;
            if length.is_some_and(|len| start >= len) {
                break;
            }
            prepared.insert(video.path(start));
            self.yield_to_playback().await;
            if body.is_none() {
                if let Some((_, len)) = video.open_page(start) {
                    if length.is_some_and(|total| total != len) {
                        return None;
                    }
                    length = Some(len);
                    continue;
                }
                // Limit the request to the next hole, staying within the head
                // or tail. A resume can be missing just one page of a batch.
                let mut end = start.checked_add(PAGE - 1)?;
                for i in 1..BATCH as u64 {
                    if index + i == HEAD_PAGES || index + i >= HEAD_PAGES + TAIL_PAGES {
                        break;
                    }
                    let next = end.checked_add(1)?;
                    if length.is_some_and(|len| next >= len) || video.open_page(next).is_some() {
                        break;
                    }
                    end = end.checked_add(PAGE)?;
                }
                let response = tokio::time::timeout(
                    Duration::from_secs(15),
                    Download::open(url, start, end, false),
                )
                .await
                .ok()??;
                let len = response.length?;
                if length.is_some_and(|total| total != len) {
                    return None;
                }
                length = Some(len);
                // A 200 response is a single continuous transfer. Stop after
                // 5 MiB even if the server sent the entire movie.
                sequential = response.end.is_none();
                body = Some(response);
            }
            let response = body.as_mut()?;
            let page = tokio::time::timeout(Duration::from_secs(15), response.page(start))
                .await
                .ok()??;
            if response.end == Some(start.checked_add(page.bytes.len() as u64)?) {
                body = None;
            }
            let writer = video.clone();
            runtime()
                .spawn_blocking(move || writer.cache(&page))
                .await
                .ok()?
                .ok()?;
        }
        if !video.ready() {
            return None;
        }
        *video.cache.prepared.lock().ok()? = prepared;
        Some(())
    }
}

// Keep disk offsets aligned with MediaExtractor reads. A short movie's tail
// may overlap the head, in which case continue sequentially to EOF.
fn offset(index: u64, length: Option<u64>, sequential: bool) -> Option<u64> {
    if index < HEAD_PAGES || sequential {
        return Some(index * PAGE);
    }
    let tail = length?.div_ceil(PAGE).saturating_sub(TAIL_PAGES);
    (tail.max(HEAD_PAGES) + (index - HEAD_PAGES)).checked_mul(PAGE)
}
fn range(header: &str, start: u64) -> Option<(u64, u64)> {
    let (region, total) = header.strip_prefix("bytes ")?.split_once('/')?;
    let (first, last) = region.split_once('-')?;
    let (first, last, total) = (
        first.parse::<u64>().ok()?,
        last.parse::<u64>().ok()?,
        total.parse::<u64>().ok()?,
    );
    (first == start && first <= last && last < total).then_some((last, total))
}
impl Video {
    fn path(&self, start: u64) -> PathBuf {
        self.dir.join(format!("{}-{start}", self.key))
    }
    fn open_page(&self, start: u64) -> Option<(fs::File, u64)> {
        let mut file = fs::File::open(self.path(start)).ok()?;
        let mut header = [0u8; 8];
        file.read_exact(&mut header).ok()?;
        let length = u64::from_le_bytes(header);
        (length > start && file.metadata().ok()?.len() == 8 + PAGE.min(length - start))
            .then_some((file, length))
    }
    fn ready(&self) -> bool {
        let Some((_, length)) = self.open_page(0) else {
            return false;
        };
        let present = |index, sequential| {
            offset(index, Some(length), sequential).is_some_and(|start| {
                start >= length || self.open_page(start).is_some_and(|(_, n)| n == length)
            })
        };
        (1..HEAD_PAGES).all(|i| present(i, false))
            && [false, true]
                .into_iter()
                .any(|seq| (HEAD_PAGES..HEAD_PAGES + TAIL_PAGES).all(|i| present(i, seq)))
    }
    fn cached(&self, start: u64) -> Option<Page> {
        let (file, length) = self.open_page(start)?;
        let mut bytes = Vec::new();
        file.take(PAGE + 1).read_to_end(&mut bytes).ok()?;
        if bytes.len() as u64 != PAGE.min(length - start) {
            return None;
        }
        Some(Page {
            start,
            bytes,
            length: Some(length),
        })
    }
    fn cache(&self, page: &Page) -> io::Result<()> {
        self.cache_with_limit(page, LIMIT)
    }
    fn cache_with_limit(&self, page: &Page, limit: u64) -> io::Result<()> {
        let Some(length) = page.length else {
            return Ok(());
        };
        let _guard = WRITER.lock().unwrap();
        if *self.stop.borrow() {
            return Ok(());
        }
        fs::create_dir_all(&self.dir)?;
        let mut files: Vec<_> = fs::read_dir(&self.dir)?
            .flatten()
            .filter_map(|f| {
                let m = f.metadata().ok()?;
                Some((m.modified().ok()?, m.len(), f.path()))
            })
            .collect();
        let mut size = files.iter().map(|f| f.1).sum::<u64>() + page.bytes.len() as u64 + 8;
        if size > limit {
            files.sort_unstable();
            let keep = self.cache.prepared.lock().unwrap();
            for (_, n, path) in files {
                if size <= limit {
                    break;
                }
                if keep.contains(&path) {
                    continue;
                }
                fs::remove_file(path)?;
                size -= n;
            }
            if size > limit {
                return Err(io::Error::other("Video cache full"));
            }
        }
        use std::io::Write;
        let tmp = Temp(self.dir.join(format!("{}.tmp", rand::random::<u64>())));
        let mut out = fs::File::create(&tmp.0)?;
        out.write_all(&length.to_le_bytes())?;
        out.write_all(&page.bytes)?;
        drop(out);
        fs::rename(&tmp.0, self.path(page.start))
    }
    // Keep network latency and disk bookkeeping off the codec thread. Dropping
    // the receiver on a seek interrupts the old request, even mid-response.
    fn read_ahead(self: &Arc<Self>, start: u64) -> mpsc::Receiver<Page> {
        let (tx, rx) = mpsc::channel(AHEAD);
        let mut stop = self.stop.subscribe();
        let video = self.clone();
        runtime().spawn(async move {
            if !*stop.borrow() {
                tokio::select! {
                    biased;
                    _ = stop.changed() => (),
                    _ = tx.closed() => (),
                    _ = video.produce(start, &tx) => (),
                }
            }
        });
        rx
    }

    async fn produce(self: &Arc<Self>, mut start: u64, tx: &mpsc::Sender<Page>) -> Option<()> {
        let mut download = None;
        loop {
            // Don't read more of the body while the consumer is paused.
            let slot = tx.reserve().await.ok()?;
            let page = self.load(start, &mut download).await?;
            start = start.checked_add(page.bytes.len() as u64)?;
            let done = page.length.is_some_and(|len| start >= len);
            slot.send(page);
            if done {
                return Some(());
            }
        }
    }

    async fn load(self: &Arc<Self>, start: u64, download: &mut Option<Download>) -> Option<Page> {
        if download.is_none() {
            let video = self.clone();
            if let Some(hit) = runtime()
                .spawn_blocking(move || video.cached(start))
                .await
                .ok()?
            {
                return Some(hit);
            }
        }
        // Time out a stalled page, not the whole response. A server ignoring
        // Range may return a long movie in a single 200 response.
        let foreground = self.cache.playback.read().await;
        let page = tokio::time::timeout(Duration::from_secs(15), async {
            if download.is_none() {
                let end = start.checked_add(BATCH as u64 * PAGE - 1)?;
                *download = Some(Download::open(&self.url, start, end, true).await?);
            }
            let body = download.as_mut()?;
            let page = body.page(start).await?;
            if body.end == Some(start.checked_add(page.bytes.len() as u64)?) {
                *download = None;
            }
            Some(page)
        })
        .await
        .ok()??;
        drop(foreground);
        let video = self.clone();
        runtime()
            .spawn_blocking(move || {
                let _ = video.cache(&page);
                page
            })
            .await
            .ok()
    }
}

struct Download {
    response: reqwest::Response,
    chunk: Bytes,
    length: Option<u64>,
    end: Option<u64>,
}
impl Download {
    async fn open(url: &str, start: u64, end: u64, allow_skip: bool) -> Option<Self> {
        if !super::valid(url) {
            return None;
        }
        static HTTP: OnceLock<reqwest::Client> = OnceLock::new();
        let response = HTTP
            .get_or_init(|| super::http_builder().build().expect("stream client"))
            .get(url)
            .header(RANGE, format!("bytes={start}-{end}"))
            .header("Accept-Encoding", "identity")
            .send()
            .await
            .ok()?;
        let (length, end, mut skip) = match response.status().as_u16() {
            206 => {
                let header = response.headers().get(CONTENT_RANGE)?.to_str().ok()?;
                let (last, total) = range(header, start)?;
                // Accept capped ranges only at page boundaries or the real EOF.
                if last > end || (last + 1 < total && (last + 1) % PAGE != 0) {
                    return None;
                }
                (Some(total), Some(last + 1), 0)
            }
            200 if start == 0 || allow_skip => (response.content_length(), None, start),
            _ => return None,
        };
        let mut body = Self {
            response,
            chunk: Bytes::new(),
            length,
            end,
        };
        while skip > 0 {
            body.chunk = body.response.chunk().await.ok()??;
            let n = skip.min(body.chunk.len() as u64);
            body.chunk = body.chunk.slice(n as usize..);
            skip -= n;
        }
        Some(body)
    }

    // Publish a page as soon as it is complete, even if the next one stalls.
    async fn page(&mut self, start: u64) -> Option<Page> {
        let want = self
            .length
            .map_or(PAGE, |len| PAGE.min(len.saturating_sub(start))) as usize;
        let mut bytes = Vec::with_capacity(want);
        while bytes.len() < want {
            if self.chunk.is_empty() {
                let Some(chunk) = self.response.chunk().await.ok()? else {
                    if self.length.is_some() {
                        return None;
                    }
                    self.length = Some(start.checked_add(bytes.len() as u64)?);
                    break;
                };
                self.chunk = chunk;
            }
            let n = self.chunk.len().min(want - bytes.len());
            bytes.extend_from_slice(&self.chunk.split_to(n));
        }
        Some(Page {
            start,
            bytes,
            length: self.length,
        })
    }
}

impl Cursor {
    fn page(&mut self, video: &Arc<Video>, start: u64) -> Option<&Page> {
        let current = self.current.as_ref();
        if current.is_some_and(|p| p.start == start) {
            return self.current.as_ref();
        }
        let sequential = current.is_some_and(|p| p.start.checked_add(PAGE) == Some(start));
        if !sequential
            && current
                .and_then(|p| p.length)
                .is_some_and(|len| len.saturating_sub(start) <= PAGE)
        {
            if self.tail.as_ref().is_none_or(|p| p.start != start) {
                self.tail = video.read_ahead(start).blocking_recv();
            }
            return self.tail.as_ref();
        }
        // Retry a failed speculative fetch on demand. If a read is already
        // blocking, let its own timeout stand instead of waiting twice.
        if !sequential
            || self
                .ahead
                .as_ref()
                .is_none_or(|q| q.is_closed() && q.is_empty())
        {
            self.ahead = Some(video.read_ahead(start));
        }
        self.current = self.ahead.as_mut()?.blocking_recv();
        self.current.as_ref()
    }
}
impl Stream {
    pub fn cancel(&self) {
        self.video.stop.send_replace(true);
    }
    // Invoked by MediaExtractor on a non-Tokio thread.
    pub fn size(&self) -> Option<u64> {
        if *self.video.stop.borrow() {
            return None;
        }
        let mut cursor = self.cursor.lock().ok()?;
        if cursor.current.is_none() {
            cursor.page(&self.video, 0)?;
        }
        cursor.current.as_ref()?.length
    }
    pub fn read_at(&self, at: u64, dst: &mut [u8]) -> Option<usize> {
        if *self.video.stop.borrow() {
            return None;
        }
        let start = at - at % PAGE;
        let mut cursor = self.cursor.lock().ok()?;
        if cursor
            .current
            .as_ref()
            .and_then(|p| p.length)
            .is_some_and(|len| at >= len)
        {
            return Some(0);
        }
        let page = cursor.page(&self.video, start)?;
        let Some(data) = page.bytes.get((at - start) as usize..) else {
            return Some(0);
        };
        let count = dst.len().min(data.len());
        dst[..count].copy_from_slice(&data[..count]);
        Some(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn content_range() {
        assert_eq!(range("bytes 3-7/9", 3), Some((7, 9)));
        for bad in ["bytes 2-7/9", "bytes 3-9/9", "bytes 3-1/5", "oops"] {
            assert_eq!(range(bad, 3), None)
        }
    }

    #[test]
    fn streaming_evicts_ordinary_pages_before_the_next_clip() {
        let dir = std::env::temp_dir().join(format!("ambient-pin-{}", rand::random::<u64>()));
        let root = dir.to_str().unwrap();
        let store = crate::Store::new(crate::Config::default(), root, root);
        let next = store.video("next");
        let active = store.video("current");
        let page = |start| Page {
            start,
            bytes: vec![0; PAGE as usize],
            length: Some(2 * PAGE),
        };
        let limit = 2 * (PAGE + 8);
        next.cache_with_limit(&page(0), limit).unwrap();
        store
            .video_cache
            .prepared
            .lock()
            .unwrap()
            .insert(next.path(0));
        active.cache_with_limit(&page(0), limit).unwrap();
        active.cache_with_limit(&page(PAGE), limit).unwrap();
        assert!(next.cached(0).is_some());
        assert!(active.cached(0).is_none());
        assert!(active.cached(PAGE).is_some());
        assert_eq!(fs::read_dir(active.dir.clone()).unwrap().count(), 2);
        fs::remove_dir_all(dir).unwrap();
    }
}
