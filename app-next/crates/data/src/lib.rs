//! Feed, history and network services. All paths are scoped to the new app.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
    time::{Duration, SystemTime, UNIX_EPOCH},
};
pub use tokio::task::JoinHandle;
use url::Url;

pub fn runtime() -> &'static tokio::runtime::Runtime {
    static RT: OnceLock<tokio::runtime::Runtime> = OnceLock::new();
    RT.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .max_blocking_threads(3)
            .thread_name("Ambient IO")
            .enable_all()
            .build()
            .expect("IO runtime")
    })
}
fn client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        reqwest::Client::builder()
            .timeout(Duration::from_secs(15))
            .connect_timeout(Duration::from_secs(8))
            .build()
            .expect("HTTP client")
    })
}
pub fn millis() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as u64
}
fn digest(s: &str) -> String {
    format!("{:x}", Sha256::digest(s))
}
#[derive(Clone, Deserialize, Default)]
#[serde(default)]
pub struct Config {
    pub server: String,
    pub rss: String,
    pub title: String,
    pub interval: u64,
    pub weather: Vec<String>,
    pub analytics: Option<Analytics>,
    pub decoders: u8,
    /// Repeatable fixture playback across process restarts.
    pub fixed_order: bool,
}
#[derive(Clone, Deserialize)]
pub struct Analytics {
    pub endpoint: String,
    pub domain: String,
}
impl Config {
    pub fn feed(&self) -> (String, bool) {
        if self.server.is_empty() {
            (self.rss.clone(), true)
        } else {
            (
                format!("{}/assets", self.server.trim_end_matches('/')),
                false,
            )
        }
    }
    pub fn event(&self, name: &'static str) {
        let Some(analytics) = self.analytics.clone() else {
            return;
        };
        runtime().spawn(async move{
            let _=client().post(format!("{}/api/event",analytics.endpoint.trim_end_matches('/')))
                .json(&json!({"name":name,"domain":analytics.domain,"url":format!("https://{}/",analytics.domain)})).send().await;
        });
    }
}
#[derive(Serialize, Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Item {
    pub link: String,
    pub description: String,
    pub attribution: String,
}
impl Item {
    pub fn video(&self) -> bool {
        self.link
            .split(['?', '#'])
            .next()
            .unwrap_or_default()
            .to_ascii_lowercase()
            .ends_with(".mp4")
    }
}
fn valid(link: &str) -> bool {
    !link.chars().any(char::is_whitespace)
        && Url::parse(link).is_ok_and(|u| matches!(u.scheme(), "http" | "https") && u.has_host())
}
#[derive(Deserialize)]
struct Rss {
    channel: Channel,
}
#[derive(Deserialize)]
struct Channel {
    #[serde(default)]
    item: Vec<Entry>,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct Entry {
    link: String,
    description: String,
    author: String,
    creator: String,
}
pub fn parse(input: &[u8], rss: bool) -> Option<Vec<Item>> {
    let mut items: Vec<Item> = if rss {
        let doc: Rss = quick_xml::de::from_reader(input).ok()?;
        doc.channel
            .item
            .into_iter()
            .map(|i| Item {
                link: i.link,
                description: i.description,
                attribution: if i.author.is_empty() {
                    i.creator
                } else {
                    i.author
                },
            })
            .collect()
    } else {
        let vals: Vec<Value> = serde_json::from_slice(input).ok()?;
        vals.into_iter()
            .filter_map(|v| {
                Some(Item {
                    link: v.get("link")?.as_str()?.into(),
                    description: v["description"].as_str().unwrap_or_default().into(),
                    attribution: v["attribution"].as_str().unwrap_or_default().into(),
                })
            })
            .collect()
    };
    let mut unique = HashSet::new();
    items.retain_mut(|i| {
        i.link = i.link.trim().into();
        valid(&i.link) && unique.insert(i.link.clone())
    });
    (!items.is_empty()).then_some(items)
}

#[derive(Serialize, Deserialize, Default, Debug)]
pub struct History {
    seen: HashSet<String>,
    last: String,
}
impl History {
    /// A bridge photo never starts a new round on its own.
    pub fn choose<'a>(
        &self,
        items: &'a [Item],
        current: Option<&Item>,
        single: bool,
        photos_only: bool,
        excluded: &HashSet<String>,
        seed: usize,
    ) -> Option<&'a Item> {
        let last = current.map_or(self.last.as_str(), |i| &i.link);
        let mut pool: Vec<_> = items
            .iter()
            .filter(|i| !excluded.contains(&i.link) && (!photos_only || !i.video()))
            .collect();
        if current.is_some() || pool.len() > 1 {
            pool.retain(|i| i.link != last)
        }
        let mut unseen: Vec<_> = pool
            .iter()
            .copied()
            .filter(|i| !self.seen.contains(&i.link))
            .collect();
        if current.is_some_and(Item::video) {
            let photos: Vec<_> = if single { &pool } else { &unseen }
                .iter()
                .copied()
                .filter(|i| !i.video())
                .collect();
            if !photos.is_empty() {
                return Some(photos[seed % photos.len()]);
            }
        }
        if unseen.is_empty() {
            unseen = pool
        }
        if unseen.is_empty() {
            None
        } else {
            Some(unseen[seed % unseen.len()])
        }
    }
    pub fn record(&mut self, items: &[Item], item: &Item) {
        let links: HashSet<_> = items.iter().map(|i| i.link.as_str()).collect();
        self.seen.retain(|s| links.contains(s.as_str()));
        if self.seen.len() >= links.len() {
            self.seen.clear()
        }
        self.seen.insert(item.link.clone());
        self.last = item.link.clone();
    }
}
#[derive(Clone)]
pub struct Store {
    pub cfg: Config,
    cache: PathBuf,
    history: PathBuf,
}
static HISTORY_LOCK: Mutex<()> = Mutex::new(());
fn save<T: Serialize>(file: &Path, value: &T) {
    if let Ok(bytes) = serde_json::to_vec(value) {
        let tmp = file.with_extension(format!("{}.part", rand::random::<u64>()));
        if fs::write(&tmp, bytes).is_ok() {
            let _ = fs::rename(tmp, file);
        }
    }
}
#[derive(Deserialize, Serialize)]
struct Cached<T> {
    expires: u64,
    value: T,
}
fn read<T: serde::de::DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_slice(&fs::read(path).ok()?).ok()
}
async fn fetch(url: &str, limit: usize) -> Option<Vec<u8>> {
    if !valid(url) {
        return None;
    }
    let mut r = client()
        .get(url)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    if r.content_length().unwrap_or_default() > limit as u64 {
        return None;
    }
    let mut buf = Vec::new();
    while let Some(chunk) = r.chunk().await.ok()? {
        if buf.len() + chunk.len() > limit {
            return None;
        }
        buf.extend_from_slice(&chunk);
    }
    Some(buf)
}
struct Temp(PathBuf);
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.0);
    }
}
impl Store {
    pub fn new(cfg: Config, cache: &str, files: &str) -> Self {
        let cache = Path::new(cache).join("ambient-v2");
        let _ = fs::create_dir_all(&cache);
        let history = Path::new(files).join(format!("seen-v2-{}.json", digest(&cfg.feed().0)));
        Self {
            cfg,
            cache,
            history,
        }
    }
    pub async fn feed(&self) -> Option<Vec<Item>> {
        let (url, rss) = self.cfg.feed();
        let file = self.cache.join(digest(&url));
        let cached = read::<Cached<Vec<Item>>>(&file)
            .filter(|c| !c.value.is_empty() && c.value.iter().all(|i| valid(&i.link)));
        if let Some(c) = cached.as_ref().filter(|c| c.expires > millis()) {
            return Some(c.value.clone());
        }
        let items = fetch(&url, 4 * 1024 * 1024)
            .await
            .and_then(|bytes| parse(&bytes, rss));
        if let Some(value) = items {
            let c = Cached {
                expires: millis() + if rss { 7_200_000 } else { 86_400_000 },
                value,
            };
            save(&file, &c);
            Some(c.value)
        } else {
            cached.map(|c| c.value)
        }
    }
    pub fn select(
        &self,
        items: &[Item],
        current: Option<&Item>,
        single: bool,
        photos_only: bool,
        excluded: &HashSet<String>,
    ) -> Option<Item> {
        if self.cfg.fixed_order {
            return History::default()
                .choose(items, current, single, photos_only, excluded, 0)
                .cloned();
        }
        let _lock = HISTORY_LOCK.lock().ok()?;
        read::<History>(&self.history)
            .unwrap_or_default()
            .choose(
                items,
                current,
                single,
                photos_only,
                excluded,
                rand::random(),
            )
            .cloned()
    }
    pub fn commit(&self, items: &[Item], item: &Item) {
        let Ok(_lock) = HISTORY_LOCK.lock() else {
            return;
        };
        let mut h = read::<History>(&self.history).unwrap_or_default();
        h.record(items, item);
        save(&self.history, &h);
    }
    pub fn invalidate(&self, url: &str) {
        let _ = fs::remove_file(self.cache.join(format!("{}.photo", digest(url))));
    }
    pub async fn photo(&self, url: &str) -> Option<PathBuf> {
        let file = self.cache.join(format!("{}.photo", digest(url)));
        if file.is_file() {
            return Some(file);
        }
        let tmp = Temp(self.cache.join(format!("{}.part", rand::random::<u64>())));
        let mut stream = client()
            .get(url)
            .send()
            .await
            .ok()?
            .error_for_status()
            .ok()?;
        let mut out = fs::File::create(&tmp.0).ok()?;
        let mut size = 0;
        while let Some(chunk) = stream.chunk().await.ok()? {
            size += chunk.len();
            if size > 48 * 1024 * 1024 {
                return None;
            }
            out.write_all(&chunk).ok()?;
        }
        drop(out);
        if size == 0 {
            return None;
        }
        fs::rename(&tmp.0, &file).ok()?;
        prune(&self.cache, &file, 128 * 1024 * 1024);
        Some(file)
    }
    pub async fn weather(&self, location: &str) -> Option<Weather> {
        let (lat, lon) = location.split_once(',')?;
        let keys: Vec<_> = self.cfg.weather.iter().filter(|k| !k.is_empty()).collect();
        if keys.is_empty() {
            return None;
        }
        let file = self.cache.join("weather.json");
        if let Some(w) =
            read::<Weather>(&file).filter(|w| w.expires > millis() && w.temp.is_finite())
        {
            return Some(w);
        }
        let key = keys[(((millis() / 60_000) + 1) % keys.len() as u64) as usize];
        let mut url = Url::parse("https://api.openweathermap.org/data/2.5/weather").ok()?;
        url.query_pairs_mut().extend_pairs([
            ("lat", lat),
            ("lon", lon),
            ("units", "metric"),
            ("appid", key.as_str()),
        ]);
        let v: Value = serde_json::from_slice(&fetch(url.as_str(), 65536).await?).ok()?;
        let w = Weather {
            temp: v["main"]["temp"].as_f64()?,
            icon: v["weather"][0]["icon"].as_str()?.into(),
            expires: millis() + 14_400_000,
        };
        if w.icon.is_empty() || !w.temp.is_finite() {
            return None;
        }
        save(&file, &w);
        Some(w)
    }
}
fn prune(dir: &Path, keep: &Path, limit: u64) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    let mut files: Vec<_> = entries
        .flatten()
        .filter_map(|f| {
            let m = f.metadata().ok()?;
            if f.path().extension()? != "photo" {
                return None;
            }
            Some((m.modified().ok()?, m.len(), f.path()))
        })
        .collect();
    files.sort_unstable();
    let mut total = files.iter().map(|x| x.1).sum::<u64>();
    for (_, size, path) in files {
        if total <= limit {
            break;
        }
        if path != keep && fs::remove_file(path).is_ok() {
            total -= size
        }
    }
}
#[derive(Serialize, Deserialize)]
pub struct Weather {
    pub temp: f64,
    pub icon: String,
    pub expires: u64,
}
pub fn icon(code: &str) -> &'static str {
    match code.get(..2) {
        Some("01") => "sunny",
        Some("03") => "cloudy",
        Some("04") => "partly_cloudy",
        Some("09") => "rain_heavy",
        Some("10") => "rain",
        Some("11") => "thunderstorms",
        Some("13") => "snow",
        Some("50") => "mist",
        _ => "sunny_s_cloudy",
    }
}
mod stream;
pub use stream::Stream;
