//! Bounded compressed video cache. Seek requests do not require a full download.
use super::{digest, runtime, Temp};
use bytes::Bytes;
use reqwest::header::{CONTENT_RANGE, RANGE};
use std::{
    fs, io,
    path::PathBuf,
    sync::{Arc, Mutex, OnceLock},
    time::Duration,
};
use tokio::sync::{mpsc, watch};
const PAGE: u64 = 256 * 1024;
const BATCH: usize = 4;
const AHEAD: usize = 2 * BATCH;
const LIMIT: u64 = 128 * 1024 * 1024;
static WRITER: Mutex<()> = Mutex::new(());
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
}
impl super::Store {
    pub fn stream(&self, url: &str) -> Stream {
        Stream {
            video: Arc::new(Video {
                dir: self.cache.join("video"),
                url: url.to_string(),
                key: digest(url),
                stop: watch::channel(false).0,
            }),
            cursor: Mutex::default(),
        }
    }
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
    fn cached(&self, start: u64) -> Option<Page> {
        let path = self.path(start);
        let file = fs::File::open(&path).ok()?;
        let mut header = [0u8; 8];
        use std::io::Read;
        let mut reader = file.take(PAGE + 9);
        reader.read_exact(&mut header).ok()?;
        let length = u64::from_le_bytes(header);
        let mut bytes = Vec::new();
        reader.read_to_end(&mut bytes).ok()?;
        if length <= start || bytes.len() as u64 != PAGE.min(length - start) {
            return None;
        }
        Some(Page {
            start,
            bytes,
            length: Some(length),
        })
    }
    fn cache(&self, page: &Page) -> io::Result<()> {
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
        if size > LIMIT {
            files.sort_unstable();
            for (_, n, path) in files {
                if size <= LIMIT {
                    break;
                }
                fs::remove_file(path)?;
                size -= n;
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
        let page = tokio::time::timeout(Duration::from_secs(15), async {
            if download.is_none() {
                *download = Some(Download::open(&self.url, start).await?);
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
    async fn open(url: &str, start: u64) -> Option<Self> {
        static HTTP: OnceLock<reqwest::Client> = OnceLock::new();
        let end = start.checked_add(BATCH as u64 * PAGE - 1)?;
        let response = HTTP
            .get_or_init(reqwest::Client::new)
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
            200 => (response.content_length(), None, start),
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
}
