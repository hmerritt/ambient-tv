//! Feed, history and network services. All paths are scoped to the new app.
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock},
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
fn http_builder() -> reqwest::ClientBuilder {
    reqwest::Client::builder().redirect(reqwest::redirect::Policy::custom(|attempt| {
        // Even a valid HTTPS feed or CDN can respond with an HTTP redirect.
        if attempt.previous().len() >= 10
            || !allowed(attempt.url())
            || (attempt.url().scheme() == "http"
                && attempt.previous().iter().any(|u| u.scheme() == "https"))
        {
            attempt.error("Disallowed redirect")
        } else {
            attempt.follow()
        }
    }))
}
fn client() -> &'static reqwest::Client {
    static CLIENT: OnceLock<reqwest::Client> = OnceLock::new();
    CLIENT.get_or_init(|| {
        http_builder()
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
        if !production_url(&analytics.endpoint, true) {
            return;
        }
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
        let path = self.link.split(['?', '#']).next().unwrap_or_default();
        path.as_bytes()[path.len().saturating_sub(4)..].eq_ignore_ascii_case(b".mp4")
    }
}
fn allowed(url: &Url) -> bool {
    url.has_host()
        && url.username().is_empty()
        && url.password().is_none()
        && (url.scheme() == "https"
            || (url.scheme() == "http" && url.host_str() == Some("127.0.0.1")))
}
fn valid(link: &str) -> bool {
    !link.chars().any(char::is_whitespace) && Url::parse(link).is_ok_and(|u| allowed(&u))
}
fn production_url(link: &str, base: bool) -> bool {
    if !valid(link) || !link.to_ascii_lowercase().starts_with("https://") || link.contains('\\') {
        return false;
    }
    let Ok(u) = Url::parse(link) else {
        return false;
    };
    if u.fragment().is_some() || (base && u.query().is_some()) || u.port() == Some(0) {
        return false;
    }
    match u.host() {
        Some(url::Host::Domain(host)) => {
            let h = host.trim_end_matches('.');
            h.contains('.')
                && !h.ends_with(".localhost")
                && !h.ends_with(".invalid")
                && h.split('.').all(|s| {
                    !s.is_empty()
                        && !s.starts_with('-')
                        && !s.ends_with('-')
                        && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
                })
        }
        Some(url::Host::Ipv4(ip)) => {
            !ip.is_loopback() && !ip.is_unspecified() && !ip.is_private() && !ip.is_link_local()
        }
        Some(url::Host::Ipv6(ip)) => {
            !ip.is_loopback() && !ip.is_unspecified() && ip.to_ipv4().is_none()
        }
        None => false,
    }
}
impl Config {
    /// Validate with the very same deserializer as the Android runtime.
    pub fn validate_release(&self) -> Result<(), &'static str> {
        if self.fixed_order || self.decoders > 2 || self.interval > 86400 {
            return Err("Invalid release playback settings");
        }
        let rss = self.server.is_empty();
        if !production_url(if rss { &self.rss } else { &self.server }, !rss) {
            return Err("Release requires a valid HTTPS server or RSS feed");
        }
        if self
            .analytics
            .as_ref()
            .is_some_and(|a| !production_url(&a.endpoint, true) || a.domain.trim().is_empty())
        {
            return Err("Invalid release analytics configuration");
        }
        Ok(())
    }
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
    link: Vec<String>,
    description: String,
    author: Vec<String>,
    creator: Vec<String>,
}
#[derive(Deserialize)]
struct Atom {
    entry: Vec<AtomEntry>,
}
#[derive(Deserialize, Default)]
#[serde(default)]
struct AtomEntry {
    link: Vec<AtomLink>,
    author: Vec<AtomAuthor>,
    summary: String,
    title: String,
}
#[derive(Deserialize)]
struct AtomLink {
    #[serde(rename = "@href", default)]
    href: String,
    #[serde(rename = "@rel", default)]
    rel: String,
}
#[derive(Deserialize)]
struct AtomAuthor {
    #[serde(default)]
    name: String,
}
fn xml<T: serde::de::DeserializeOwned>(input: &[u8]) -> Option<T> {
    // Authors and links can be separated by other tags. Bound the lookahead
    // that quick-xml uses to collect non-contiguous lists from remote feeds.
    let mut reader = quick_xml::de::Deserializer::from_reader(input);
    reader.event_buffer_size(std::num::NonZeroUsize::new(4096));
    T::deserialize(&mut reader).ok()
}
fn parse_xml(input: &[u8]) -> Option<Vec<Item>> {
    if let Some(doc) = xml::<Rss>(input) {
        return Some(
            doc.channel
                .item
                .into_iter()
                .filter_map(|i| {
                    Some(Item {
                        link: i.link.into_iter().find(|s| valid(s.trim()))?,
                        description: i.description,
                        attribution: i
                            .author
                            .into_iter()
                            .chain(i.creator)
                            .next()
                            .unwrap_or_default(),
                    })
                })
                .collect(),
        );
    }
    let doc: Atom = xml(input)?;
    Some(
        doc.entry
            .into_iter()
            .filter_map(|i| {
                Some(Item {
                    link: i
                        .link
                        .into_iter()
                        .find(|l| l.rel != "enclosure" && valid(l.href.trim()))?
                        .href,
                    description: if i.summary.is_empty() {
                        i.title
                    } else {
                        i.summary
                    },
                    attribution: i
                        .author
                        .into_iter()
                        .next()
                        .map(|a| a.name)
                        .unwrap_or_default(),
                })
            })
            .collect(),
    )
}
pub fn parse(input: &[u8], rss: bool) -> Option<Vec<Item>> {
    let mut items: Vec<Item> = if rss {
        parse_xml(input)?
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
        let choices = self.eligible(items, current, single, photos_only, excluded);
        (!choices.is_empty()).then(|| choices[seed % choices.len()])
    }

    // Work out repeat and decoder rules on the full feed before preferring a disk hit.
    fn eligible<'a>(
        &self,
        items: &'a [Item],
        current: Option<&Item>,
        single: bool,
        photos_only: bool,
        excluded: &HashSet<String>,
    ) -> Vec<&'a Item> {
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
                return photos;
            }
        }
        if unseen.is_empty() {
            unseen = pool
        }
        unseen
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
    next: PathBuf,
    video_cache: Arc<stream::VideoCache>,
}
static HISTORY_LOCK: Mutex<()> = Mutex::new(());
fn save<T: Serialize>(file: &Path, value: &T) -> bool {
    let Ok(bytes) = serde_json::to_vec(value) else {
        return false;
    };
    let tmp = Temp(file.with_extension(format!("{}.part", rand::random::<u64>())));
    fs::write(&tmp.0, bytes).is_ok() && fs::rename(&tmp.0, file).is_ok()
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
        let key = digest(&cfg.feed().0);
        let history = Path::new(files).join(format!("seen-v2-{key}.json"));
        let next = cache.join(format!("next-{key}.json"));
        Self {
            cfg,
            cache,
            history,
            next,
            video_cache: Arc::default(),
        }
    }
    fn cached_feed(&self) -> Option<Cached<Vec<Item>>> {
        read::<Cached<Vec<Item>>>(&self.cache.join(digest(&self.cfg.feed().0)))
            .filter(|c| !c.value.is_empty() && c.value.iter().all(|i| self.media_allowed(&i.link)))
    }
    fn media_allowed(&self, link: &str) -> bool {
        valid(link)
            && (link
                .get(..8)
                .is_some_and(|s| s.eq_ignore_ascii_case("https://"))
                || self.cfg.feed().0.starts_with("http://127.0.0.1:"))
    }
    pub async fn feed(&self) -> Option<Vec<Item>> {
        let cached = self.cached_feed();
        if cached.as_ref().is_some_and(|feed| feed.expires > millis()) {
            return cached.map(|feed| feed.value);
        }
        self.refresh()
            .await
            .or_else(|| cached.map(|feed| feed.value))
    }
    async fn refresh(&self) -> Option<Vec<Item>> {
        let (url, rss) = self.cfg.feed();
        let file = self.cache.join(digest(&url));
        let items = fetch(&url, 4 * 1024 * 1024)
            .await
            .and_then(|bytes| parse(&bytes, rss));
        if let Some(mut value) = items {
            value.retain(|i| self.media_allowed(&i.link));
            if value.is_empty() {
                return None;
            }
            let c = Cached {
                expires: millis() + if rss { 7_200_000 } else { 86_400_000 },
                value,
            };
            save(&file, &c);
            Some(c.value)
        } else {
            None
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
        let history = self.history();
        let choices = history.eligible(items, current, single, photos_only, excluded);
        if choices.is_empty() {
            return None;
        }
        if let Some(item) = self.prepared(&history, &choices) {
            return Some(item.clone());
        }
        let index = rand::random::<usize>() % choices.len();
        if current.is_none() {
            // Randomize the starting point to avoid replaying in feed order.
            let (before, after) = choices.split_at(index);
            if let Some(hit) = after.iter().chain(before).find(|i| self.ready(i)) {
                return Some((*hit).clone());
            }
        }
        Some(choices[index].clone())
    }
    pub fn commit(&self, items: &[Item], item: &Item) {
        let Ok(_lock) = HISTORY_LOCK.lock() else {
            return;
        };
        let mut h = read::<History>(&self.history).unwrap_or_default();
        h.record(items, item);
        save(&self.history, &h);
    }
    fn photo_path(&self, url: &str) -> PathBuf {
        self.cache.join(format!("{}.photo", digest(url)))
    }
    pub fn invalidate(&self, url: &str) {
        let _ = fs::remove_file(self.photo_path(url));
    }
    pub async fn photo(&self, url: &str) -> Option<PathBuf> {
        self.download_photo(url, false).await
    }
    async fn download_photo(&self, url: &str, speculative: bool) -> Option<PathBuf> {
        if !self.media_allowed(url) {
            return None;
        }
        let file = self.photo_path(url);
        if file.metadata().is_ok_and(|m| m.is_file() && m.len() > 0) {
            return Some(file);
        }
        let tmp = Temp(self.cache.join(format!("{}.part", rand::random::<u64>())));
        if speculative {
            self.yield_to_playback().await;
        }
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
            if speculative {
                self.yield_to_playback().await;
            }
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
        if let Some(w) = read::<Weather>(&file).filter(|w| w.fresh(millis())) {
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
impl Weather {
    pub fn fresh(&self, now: u64) -> bool {
        self.expires > now && self.temp.is_finite() && !self.icon.is_empty()
    }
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
mod prefetch;
mod stream;
pub use stream::Stream;
