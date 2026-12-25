//! One playback session per window. Platform operations live in the host and canvas.
mod host;
#[cfg(test)]
mod tests;
use data::{runtime, Item, JoinHandle, Store, Weather};
pub use host::Host;
use runtime_core::{
    backend::{Canvas, Status},
    Draw, Event, Wait,
};
use scene::{Credits, Overlay, Recovery, Timeline, CHEVRON, NEVER, WEATHER};
use std::sync::mpsc::{self, Receiver, Sender};

enum ResultMsg<P> {
    LoadingPhoto(u64, String),
    Selected(u64, Vec<Item>, Option<Item>, Option<P>),
    Weather(u64, Option<Weather>),
}
struct Layer {
    id: u64,
    item: Item,
    live: bool,
    credits: Credits,
}
impl Layer {
    fn new(id: u64, item: Item) -> Self {
        Self {
            id,
            live: item.video(),
            credits: Credits::from(&item),
            item,
        }
    }
}
pub struct Ambient<H: Host> {
    ctx: H,
    store: Store,
    time: Timeline,
    tx: Sender<ResultMsg<<H::Surface as Canvas>::Photo>>,
    rx: Receiver<ResultMsg<<H::Surface as Canvas>::Photo>>,
    epoch: u64,
    next: u64,
    items: Vec<Item>,
    recovery: Recovery,
    loading_photo: Option<String>,
    old: Option<Layer>,
    current: Option<Layer>,
    pending: Option<Layer>,
    resume: Option<Item>,
    work: Option<JoinHandle<()>>,
    prefetch: Option<JoinHandle<()>>,
    forecast: Option<JoinHandle<()>>,
    single: bool,
    show_title: bool,
    clock: String,
    minute: u64,
    weather: Option<Weather>,
    weather_due: u64,
    weather_at: u64,
    skip_requested: bool,
    user_playback: bool,
    announced: Option<(u64, u64, u64, bool)>,
    started: u64,
    usage: usize,
    elapsed: u64,
}
impl<H: Host> Ambient<H> {
    pub fn new(ctx: H) -> Self {
        let cfg: data::Config = serde_json::from_str(&ctx.config()).unwrap_or_default();
        let time = Timeline::new(cfg.interval);
        let single = cfg.decoders == 1;
        let store = Store::new(cfg, &ctx.cache_dir(), &ctx.data_dir());
        let (tx, rx) = mpsc::channel();
        H::log(if !ctx.interactive() {
            "Session dream"
        } else {
            "Session launcher"
        });

        let show_title = store.take_startup_title();
        let mut app = Ambient {
            ctx,
            store,
            time,
            tx,
            rx,
            epoch: 0,
            next: 10,
            items: Vec::new(),
            recovery: Recovery::default(),
            loading_photo: None,
            old: None,
            current: None,
            pending: None,
            resume: None,
            work: None,
            prefetch: None,
            forecast: None,
            single,
            show_title,
            clock: String::new(),
            minute: 0,
            weather: None,
            weather_due: 0,
            weather_at: 0,
            skip_requested: false,
            user_playback: false,
            announced: None,
            started: 0,
            usage: 0,
            elapsed: 0,
        };
        // Select the asset and start decoding while the host prepares the first frame.
        app.load(None, 0, false);
        app.store.cfg.event("pageview");
        app
    }
}

impl<H: Host> Drop for Ambient<H> {
    fn drop(&mut self) {
        // The session may end before its first surface ever becomes active.
        self.cancel();
        if let Some(job) = self.forecast.take() {
            job.abort();
        }
    }
}

impl<H: Host> Ambient<H> {
    fn cancel(&mut self) {
        self.next += 1;
        self.loading_photo = None;
        if let Some(job) = self.work.take() {
            job.abort()
        }
        if let Some(job) = self.prefetch.take() {
            job.abort()
        }
    }
    fn load(&mut self, c: Option<&H::Surface>, now: u64, photos_only: bool) {
        self.cancel();
        let id = self.next;
        let ctx = self.ctx.clone();
        let store = self.store.clone();
        let tx = self.tx.clone();
        // A snapshot is a temporary placeholder, never a playing one-item feed.
        let current = self
            .current
            .as_ref()
            .filter(|l| l.live || !l.item.video())
            .map(|l| l.item.clone());
        let single = self.single;
        let excluded = self.recovery.excluded();
        let resume = self.resume.take().filter(|i| !excluded.contains(&i.link));
        let (w, h) = c.map_or((0, 0), |c| (c.screen().2 as i32, c.screen().3 as i32));
        self.time.begin(now);
        self.work = Some(runtime().spawn(async move {
            let (items, item) = store
                .playback(resume, current.as_ref(), single, photos_only, &excluded)
                .await;
            let mut photo = None;
            if let Some(i) = item.as_ref().filter(|i| !i.video()) {
                let _ = tx.send(ResultMsg::LoadingPhoto(id, i.link.clone()));
                if let Some(path) = store.photo(&i.link).await {
                    let worker = ctx.clone();
                    photo = runtime()
                        .spawn_blocking(move || worker.photo(path.to_str()?, w, h))
                        .await
                        .ok()
                        .flatten();
                    if photo.is_none() {
                        store.invalidate(&i.link)
                    }
                }
            }
            if tx.send(ResultMsg::Selected(id, items, item, photo)).is_ok() {
                ctx.redraw()
            }
        }));
    }
    fn update_weather(&mut self) {
        self.weather_due = NEVER;
        if !self.store.cfg.weather.iter().any(|k| !k.is_empty()) {
            return;
        }
        let (ctx, store, tx, epoch) = (
            self.ctx.clone(),
            self.store.clone(),
            self.tx.clone(),
            self.epoch,
        );
        self.forecast = Some(runtime().spawn(async move {
            let result = store.weather(&ctx.location()).await;
            if tx.send(ResultMsg::Weather(epoch, result)).is_ok() {
                ctx.redraw()
            }
        }));
    }
    fn display(&mut self, layer: Layer, now: u64) {
        self.show_title = false;
        self.user_playback = std::mem::take(&mut self.skip_requested) && layer.live;
        if self
            .current
            .as_ref()
            .is_some_and(|l| !l.live && l.item.link == layer.item.link)
        {
            // Restarting the decoder behind a held frame is not another view.
            self.old = self.current.replace(layer);
            self.time.show(now);
            self.time.finish = now;
            H::log("Restored video playback");
            return;
        }
        let store = self.store.clone();
        let excluded = self.recovery.excluded();
        let items: Vec<_> = self
            .items
            .iter()
            .filter(|i| !excluded.contains(&i.link))
            .cloned()
            .collect();
        let item = layer.item.clone();
        let single = self.single;
        let ctx = self.ctx.clone();
        // The view must survive a quick Home/skip even if prefetch is cancelled.
        let committed = runtime().spawn_blocking(move || {
            store.commit(&items, &item);
            (store, item)
        });
        self.prefetch = Some(runtime().spawn(async move {
            if let Ok((store, item)) = committed.await {
                if !ctx.allow_prefetch() {
                    // Keep stale-feed refresh independent of speculative media.
                    let _ = store.feed().await;
                    return;
                }
                if let Some(next) = store.prefetch(&item, single, &excluded).await {
                    H::log(if next.video() {
                        "Prefetched video"
                    } else {
                        "Prefetched photo"
                    });
                }
            }
        }));
        self.store.cfg.event("image/view");
        H::log(&format!(
            "Ready {} id={} t={}ms",
            if layer.live { "video" } else { "photo" },
            layer.id,
            now
        ));
        self.old = self.current.replace(layer);
        self.time.show(now);
    }
    fn fail(&mut self, c: &mut H::Surface, now: u64) {
        self.skip_requested = false;
        self.cancel();
        if let Some(p) = self.pending.take() {
            c.remove(p.id)
        }
        self.recovery.retry_if_exhausted(&self.items);
        self.time.fail(now);
        H::log("Load failed, retaining last good scene");
    }
    fn video_error(&mut self, c: &mut H::Surface, now: u64, layer: Layer, codec_unavailable: bool) {
        c.remove(layer.id);
        if codec_unavailable && self.current.as_ref().is_some_and(|l| l.live) && !self.single {
            // The second codec may be unsupported despite driver capability reports.
            self.single = true;
            H::log("Retrying with one decoder");
            self.load(Some(c), now, false);
        } else {
            self.failed_item(c, now, &layer.item.link);
        }
    }
    fn failed_item(&mut self, c: &mut H::Surface, now: u64, link: &str) {
        self.recovery.exclude(link, now);
        let current = self.current.as_ref().map(|l| &l.item);
        if let Some(held) = self
            .current
            .as_ref()
            .filter(|l| l.item.video() && !l.live && self.recovery.available(&l.item))
        {
            self.resume = Some(held.item.clone());
            self.load(Some(c), now, false);
        } else if self.recovery.can_retry(&self.items, current) {
            let prefer_photo = self.items.iter().any(|i| {
                !i.video() && self.recovery.available(i) && current.is_none_or(|v| v.link != i.link)
            });
            self.load(Some(c), now, prefer_photo);
        } else {
            self.fail(c, now);
        }
    }
    fn selected(
        &mut self,
        c: &mut H::Surface,
        now: u64,
        item: Option<Item>,
        bmp: Option<<H::Surface as Canvas>::Photo>,
    ) {
        self.work = None;
        self.loading_photo = None;
        let Some(item) = item else {
            self.skip_requested = false;
            if self.current.is_some() && !self.items.is_empty() {
                self.time.later(now)
            } else {
                self.fail(c, now)
            }
            return;
        };
        let layer = Layer::new(self.next, item);
        if !layer.live {
            if bmp.is_some_and(|b| c.upload(layer.id, b)) {
                self.display(layer, now)
            } else {
                self.store.invalidate(&layer.item.link);
                self.failed_item(c, now, &layer.item.link);
            }
            return;
        }
        let mut barrier = None;
        if let Some(active) = self.current.as_mut().filter(|l| self.single && l.live) {
            c.image(active.id, c.screen(), 1.);
            barrier = c.freeze(active.id);
            if barrier.is_none() {
                self.fail(c, now);
                return;
            }
            active.live = false;
            H::log("Held last video frame");
        }
        if c.play(
            layer.id,
            std::sync::Arc::new(Source(self.store.stream(&layer.item.link))),
            barrier,
        ) {
            self.pending = Some(layer)
        } else {
            self.video_error(c, now, layer, false)
        }
    }
    fn update(&mut self, c: &mut H::Surface, now: u64) {
        if self.pending.as_ref().is_some_and(|p| p.id != self.next) {
            if let Some(p) = self.pending.take() {
                c.remove(p.id)
            }
        }
        if now >= self.time.finish {
            if let Some(old) = self.old.take() {
                c.remove(old.id)
            }
        }
        if let Some(l) = self.old.as_ref().filter(|l| l.live) {
            c.video_status(l.id);
        }
        if let Some(l) = self.current.as_mut().filter(|l| l.live) {
            if matches!(
                c.video_status(l.id),
                Status::Failed | Status::CodecUnavailable
            ) {
                let failed = l.item.link.clone();
                c.image(l.id, c.screen(), 1.);
                if let Some(old) = self.old.take() {
                    c.remove(l.id);
                    *l = old;
                    self.time.finish = 0;
                } else {
                    if c.freeze(l.id).is_none() {
                        c.remove(l.id)
                    }
                    l.live = false;
                }
                self.cancel();
                self.time.deadline = NEVER;
                if let Some(p) = self.pending.take() {
                    c.remove(p.id)
                }
                self.failed_item(c, now, &failed);
            }
        }
        if now >= self.time.rotate.max(self.time.finish) {
            if let Some(p) = self.pending.take() {
                c.remove(p.id)
            }
            self.recovery.begin_rotation(now);
            self.load(Some(c), now, false)
        }
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                ResultMsg::LoadingPhoto(id, link) if id == self.next => {
                    self.loading_photo = Some(link)
                }
                ResultMsg::Selected(id, items, item, bmp) if id == self.next => {
                    self.items = items;
                    self.selected(c, now, item, bmp);
                }
                ResultMsg::Weather(epoch, result) if epoch == self.epoch => {
                    self.weather_due = now + 300_000;
                    if let Some(w) = result.filter(|w| w.fresh(data::millis())) {
                        self.weather_due = now + w.expires.saturating_sub(data::millis()).max(1000);
                        self.weather_at = now;
                        c.remove(WEATHER);
                        self.weather = Some(w)
                    }
                }
                _ => {}
            }
        }
        if let Some(p) = self.pending.take() {
            match c.video_status(p.id) {
                Status::Playing => self.display(p, now),
                Status::Waiting => self.pending = Some(p),
                Status::Failed => self.video_error(c, now, p, false),
                Status::CodecUnavailable => self.video_error(c, now, p, true),
            }
        }
        // A static scene can sleep until the deadline. Drain any completed
        // results and identify an in-flight photo before timing it out.
        if now >= self.time.deadline {
            if let Some(p) = self.pending.take() {
                self.video_error(c, now, p, false)
            } else if let Some(link) = self.loading_photo.take() {
                self.failed_item(c, now, &link)
            } else {
                self.fail(c, now)
            }
        }
    }
    fn update_overlay(&mut self, now: u64) {
        if now >= self.minute {
            self.clock = self.ctx.clock();
            self.minute = now + 60000 - data::millis() % 60000;
        }
        if self
            .weather
            .as_ref()
            .is_some_and(|w| !w.fresh(data::millis()))
        {
            self.weather = None;
            self.weather_at = 0;
            self.announced = None;
        }
        if now >= self.weather_due {
            self.update_weather()
        }
    }
    fn update_launcher(&mut self) {
        if !self.ctx.interactive() {
            return;
        }
        let media = self.current.as_ref().filter(|l| l.live || !l.item.video());
        let playing = self.user_playback && media.is_some_and(|l| l.live);
        let state = (
            media.map_or(0, |l| l.id),
            self.minute,
            self.weather_at,
            playing,
        );
        if self.announced == Some(state) {
            return;
        }
        self.announced = Some(state);
        let mut description = self.clock.clone();
        if let Some(w) = &self.weather {
            description.push_str(&format!(
                ", {:.0} degrees Celsius, {}",
                w.temp,
                data::icon(&w.icon).replace('_', " ")
            ));
        }
        if let Some(layer) = media {
            for label in [&layer.credits.title, &layer.credits.by] {
                if !label.is_empty() {
                    description.push_str(", ");
                    description.extend(label.chars().take(350));
                }
            }
        }
        self.ctx
            .scene_changed(description, media.is_some(), playing);
    }
    fn analytics(&mut self, now: u64) -> u64 {
        const USAGE: [(u64, &str); 7] = [
            (600, "sessiontime/10m"),
            (1800, "sessiontime/30m"),
            (3600, "sessiontime/1h"),
            (21600, "sessiontime/6h"),
            (43200, "sessiontime/12h"),
            (86400, "sessiontime/24h"),
            (604800, "sessiontime/1w"),
        ];
        if self.store.cfg.analytics.is_none() {
            return NEVER;
        }
        while let Some(&(s, name)) = USAGE.get(self.usage) {
            let due = self.started + (s * 1000).saturating_sub(self.elapsed);
            if now < due {
                return due;
            }
            self.store.cfg.event(name);
            self.usage += 1;
        }
        NEVER
    }
}
impl<H: Host> Ambient<H> {
    pub fn event(&mut self, event: Event, now: u64) {
        match event {
            Event::Active(true) => {
                self.time.activate(now);
                self.started = now;
                self.minute = 0;
                self.weather_due = 0;
            }
            Event::Active(false) => {
                self.show_title = false;
                self.elapsed += now - self.started;
                self.epoch += 1;
                self.cancel();
                if let Some(job) = self.forecast.take() {
                    job.abort()
                }
                if let Some(l) = self.current.take() {
                    self.resume = Some(l.item)
                }
                self.old = None;
                self.pending = None;
                self.time.suspend();
                self.skip_requested = false;
                self.user_playback = false;
                self.update_launcher();
            }
            Event::Select | Event::Tap { .. }
                if self.ctx.interactive() && self.current.is_some() =>
            {
                if self.time.press(now) {
                    self.skip_requested = true;
                    self.cancel();
                    self.time.deadline = NEVER;
                    self.store.cfg.event("image/skip");
                }
            }
            Event::LocationChanged => {
                self.epoch += 1;
                self.weather_due = 0;
                if let Some(job) = self.forecast.take() {
                    job.abort()
                }
            }
            Event::LowMemory => {
                self.single = true;
                self.time.finish = 0;
            }
            _ => {}
        }
    }
    pub fn draw(&mut self, c: &mut H::Surface, now: u64) -> Wait {
        self.update(c, now);
        // Keep the previous window/buffer until the first asset can cover it. A
        // slow network miss must still yield a responsive window within a second.
        if self.current.is_none() && !self.show_title && now < self.started + 1000 {
            return Wait::DeferUntil(self.started + 1000);
        }
        if self.time.overlay != now {
            self.update_overlay(now);
        }
        self.update_launcher();
        c.clear(0xffffff);
        let screen = c.screen();
        if let Some(old) = &self.old {
            c.image(old.id, screen, 1.)
        }
        if let Some(l) = &self.current {
            c.image(l.id, screen, self.time.blend(now))
        }
        if self.time.arrow(now) > 0. {
            c.icon(CHEVRON, "icons/chevron-right.png");
        }
        if let Some(w) = &self.weather {
            c.icon(WEATHER, &format!("icons/{}.png", data::icon(&w.icon)));
        }
        let overlay = Overlay {
            screen,
            dp: c.scale().0,
            sp: c.scale().1,
            clock: &self.clock,
            weather: self.weather.as_ref().map(|w| (w, self.weather_at)),
            credits: self.current.as_ref().map(|l| &l.credits),
            title: self.show_title.then_some(self.store.cfg.title.as_str()),
        };
        let safe = c.safe_area();
        overlay.draw_in(c, &self.time, now, safe);
        let next = self
            .analytics(now)
            .min(self.time.next(now))
            .min(self.minute)
            .min(self.weather_due);
        if next <= now || (self.weather.is_some() && now < self.weather_at + 1000) {
            Wait::Frame
        } else {
            Wait::Until(next)
        }
    }
}

struct Source(data::Stream);
impl runtime_core::backend::Source for Source {
    fn size(&self) -> Option<u64> {
        self.0.size()
    }
    fn read_at(&self, pos: u64, buf: &mut [u8]) -> Option<usize> {
        self.0.read_at(pos, buf)
    }
    fn cancel(&self) {
        self.0.cancel()
    }
}
