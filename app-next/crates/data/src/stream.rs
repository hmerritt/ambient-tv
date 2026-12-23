//! Bounded compressed video cache. Seek requests do not require a full download.
use super::{client, digest, runtime, Temp};
use reqwest::header::{CONTENT_RANGE, RANGE};
use std::{fs, io, path::PathBuf, sync::Mutex};
use tokio::sync::watch;
const PAGE: u64 = 256 * 1024;
const LIMIT: u64 = 128 * 1024 * 1024;
static WRITER: Mutex<()> = Mutex::new(());
struct Page {
    start: u64,
    bytes: Vec<u8>,
    length: Option<u64>,
}
pub struct Stream {
    dir: PathBuf,
    url: String,
    key: String,
    stop: watch::Sender<bool>,
    page: Mutex<Option<Page>>,
}
impl super::Store {
    pub fn stream(&self, url: &str) -> Stream {
        Stream {
            dir: self.cache.join("video"),
            url: url.to_string(),
            key: digest(url),
            stop: watch::channel(false).0,
            page: Mutex::new(None),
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
impl Stream {
    pub fn cancel(&self) {
        self.stop.send_replace(true);
    }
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
    async fn fetch(&self, start: u64) -> Option<Page> {
        let end = start.checked_add(PAGE - 1)?;
        let mut r = client()
            .get(&self.url)
            .header(RANGE, format!("bytes={start}-{end}"))
            .header("Accept-Encoding", "identity")
            .send()
            .await
            .ok()?;
        let (length, mut skip) = match r.status().as_u16() {
            206 => {
                let (last, total) = range(r.headers().get(CONTENT_RANGE)?.to_str().ok()?, start)?;
                if last < end.min(total - 1) {
                    return None;
                }
                (Some(total), 0)
            }
            200 => (r.content_length(), start),
            _ => return None,
        };
        let want = length.map_or(PAGE, |l| PAGE.min(l.saturating_sub(start))) as usize;
        let mut bytes = Vec::with_capacity(want);
        while bytes.len() < want {
            let Some(chunk) = r.chunk().await.ok()? else {
                if length.is_some() {
                    return None;
                }
                break;
            };
            let n = (chunk.len() as u64).min(skip);
            skip -= n;
            let data = &chunk[n as usize..];
            bytes.extend_from_slice(&data[..data.len().min(want - bytes.len())]);
        }
        let length = length.or_else(|| (bytes.len() < want).then_some(start + bytes.len() as u64));
        Some(Page {
            start,
            length,
            bytes,
        })
    }
    fn load(&self, start: u64) -> Option<Page> {
        let mut rx = self.stop.subscribe();
        if *rx.borrow() {
            return None;
        }
        if let Some(hit) = self.cached(start) {
            return Some(hit);
        }
        let page = runtime().block_on(async {
            tokio::select! {biased;_=rx.changed()=>None,result=self.fetch(start)=>result}
        })?;
        let _ = self.cache(&page);
        Some(page)
    }
    // Invoked by MediaExtractor on a non-Tokio thread.
    pub fn size(&self) -> Option<u64> {
        let mut slot = self.page.lock().ok()?;
        if slot.is_none() {
            *slot = self.load(0)
        }
        slot.as_ref()?.length
    }
    pub fn read_at(&self, at: u64, dst: &mut [u8]) -> Option<usize> {
        if *self.stop.borrow() {
            return None;
        }
        let start = at - at % PAGE;
        let mut slot = self.page.lock().ok()?;
        if slot
            .as_ref()
            .and_then(|p| p.length)
            .is_some_and(|len| at >= len)
        {
            return Some(0);
        }
        if slot.as_ref().is_none_or(|p| p.start != start) {
            *slot = self.load(start)
        }
        let page = slot.as_ref()?;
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
