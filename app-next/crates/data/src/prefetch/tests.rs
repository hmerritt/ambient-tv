use super::*;
use crate::{digest, runtime, Cached, Config};
use std::{
    fs,
    io::{BufRead, BufReader, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    thread,
    time::{Duration, Instant},
};

struct Fixture {
    dir: PathBuf,
    listener: TcpListener,
    store: Store,
    items: Vec<Item>,
}

impl Fixture {
    fn new(names: &[&str]) -> Self {
        let dir = std::env::temp_dir().join(format!("ambient-prefetch-{}", rand::random::<u64>()));
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let server = format!("http://{}", listener.local_addr().unwrap());
        let items = names
            .iter()
            .map(|name| Item {
                link: format!("{server}/{name}"),
                ..Item::default()
            })
            .collect();
        let path = dir.to_str().unwrap();
        let store = Store::new(
            Config {
                server,
                ..Config::default()
            },
            path,
            path,
        );
        let f = Self {
            dir,
            listener,
            store,
            items,
        };
        f.feed(&f.items, u64::MAX);
        f.store.commit(&f.items, &f.items[0]);
        f
    }

    fn feed(&self, items: &[Item], expires: u64) {
        save(
            &self.store.cache.join(digest(&self.store.cfg.feed().0)),
            &Cached {
                expires,
                value: items,
            },
        );
    }

    fn restart(&self) -> Store {
        let path = self.dir.to_str().unwrap();
        Store::new(self.store.cfg.clone(), path, path)
    }

    fn server(&self, handler: impl FnOnce(TcpListener) + Send + 'static) -> thread::JoinHandle<()> {
        let listener = self.listener.try_clone().unwrap();
        thread::spawn(move || handler(listener))
    }

    fn prefetch(&self) -> Option<Item> {
        runtime().block_on(async {
            tokio::time::timeout(
                Duration::from_secs(5),
                self.store.prefetch(&self.items[0], false, &HashSet::new()),
            )
            .await
            .unwrap()
        })
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        fs::remove_dir_all(&self.dir).unwrap();
    }
}

#[test]
fn only_loopback_feeds_can_load_cleartext_test_assets() {
    let mut f = Fixture::new(&["local.jpg"]);
    let local = &f.items[0].link;
    assert!(f.store.media_allowed(local));
    assert!(!f.store.media_allowed("http://example.org/remote.mp4"));
    f.store.cfg.server = "https://example.org".into();
    f.feed(&f.items, u64::MAX);
    assert!(f.store.cached_feed().is_none());
    assert!(!f.store.media_allowed(local));
    assert!(f.store.media_allowed("https://example.org/remote.mp4"));
}

#[test]
fn failed_asset_is_skipped_even_when_prefetched() {
    let f = Fixture::new(&["ok.jpg", "broken.jpg"]);
    fs::write(f.store.photo_path(&f.items[1].link), b"invalid image").unwrap();
    assert_eq!(f.prefetch().as_ref(), Some(&f.items[1]));
    assert!(f.store.next.exists());
    let blocked = HashSet::from([f.items[1].link.clone()]);
    assert!(runtime()
        .block_on(f.store.prefetch(&f.items[0], false, &blocked))
        .is_none());
    assert!(f
        .store
        .select(&f.items, Some(&f.items[0]), false, false, &blocked)
        .is_none());
}

#[test]
fn startup_title_is_once_per_install_even_without_a_successful_download() {
    let f = Fixture::new(&["first.jpg"]);
    fs::remove_file(&f.store.history).unwrap();
    assert!(f.store.take_startup_title());
    assert!(!f.restart().take_startup_title());
    fs::remove_dir_all(&f.store.cache).unwrap();
    let files = f.dir.to_str().unwrap();
    let other_feed = Store::new(Config::default(), files, files);
    assert!(!other_feed.take_startup_title());
}

#[test]
fn upgraded_or_cached_install_skips_the_title_without_a_marker() {
    let f = Fixture::new(&["first.jpg"]);
    assert!(!f.store.take_startup_title());

    let f = Fixture::new(&["first.jpg"]);
    fs::remove_file(&f.store.history).unwrap();
    fs::write(f.store.photo_path(&f.items[0].link), b"photo").unwrap();
    assert!(!f.store.take_startup_title());
    f.store.invalidate(&f.items[0].link);
    assert!(!f.restart().take_startup_title());
}

fn request(listener: &TcpListener, path: &str) -> (TcpStream, String) {
    listener.set_nonblocking(true).unwrap();
    let deadline = Instant::now() + Duration::from_secs(3);
    let socket = loop {
        match listener.accept() {
            Ok((socket, _)) => break socket,
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock && Instant::now() < deadline => {
                thread::sleep(Duration::from_millis(2));
            }
            Err(e) => panic!("Expected a request for {path}: {e}"),
        }
    };
    socket.set_nonblocking(false).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_secs(3)))
        .unwrap();
    let mut reader = BufReader::new(socket);
    let mut headers = String::new();
    while !headers.ends_with("\r\n\r\n") {
        assert!(reader.read_line(&mut headers).unwrap() > 0);
    }
    assert!(headers.starts_with(&format!("GET /{path} ")), "{headers}");
    (reader.into_inner(), headers.to_ascii_lowercase())
}

fn respond(socket: &mut TcpStream, bytes: &[u8]) {
    write!(
        socket,
        "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        bytes.len()
    )
    .unwrap();
    socket.write_all(bytes).unwrap();
}

#[test]
fn photo_survives_restart_and_refresh_without_recording_a_view() {
    let f = Fixture::new(&["a.jpg", "b.jpg"]);
    let server = f.server(|listener| respond(&mut request(&listener, "b.jpg").0, b"photo"));
    assert_eq!(f.prefetch().unwrap(), f.items[1]);
    server.join().unwrap();
    let restarted = f.restart();
    let history = restarted.history();
    assert_eq!(history.last, f.items[0].link);
    assert_eq!(history.seen.len(), 1);
    let mut feed = f.items.clone();
    feed[1].attribution = "new credit".to_owned();
    feed.push(Item {
        link: format!("{}/c.jpg", f.store.cfg.server),
        ..Item::default()
    });
    fs::write(restarted.photo_path(&feed[2].link), "other").unwrap();
    f.feed(&feed, 0);
    // No server responds during this launch. Even a stale list must work.
    let launch = |resume| {
        runtime().block_on(async {
            tokio::time::timeout(
                Duration::from_secs(1),
                restarted.playback(resume, None, false, false, &HashSet::new()),
            )
            .await
            .unwrap()
            .1
            .unwrap()
        })
    };
    assert_eq!(launch(None), feed[1]);
    assert_eq!(launch(Some(feed[0].clone())), feed[0]);
    assert_eq!(
        restarted.select(&feed, Some(&feed[0]), false, false, &HashSet::new()),
        Some(feed[1].clone())
    );
    assert_eq!(
        restarted.select(
            &feed,
            None,
            false,
            false,
            &HashSet::from([feed[1].link.clone()])
        ),
        Some(feed[2].clone())
    );
    restarted.invalidate(&feed[1].link);
    assert_eq!(launch(None), feed[2]);
    restarted.commit(&feed, &feed[2]);
    // Only the missing item is unseen. Don't fall back to a cached repeat.
    fs::write(restarted.photo_path(&feed[0].link), "seen").unwrap();
    assert_eq!(
        restarted.select(&feed, None, false, false, &HashSet::new()),
        Some(feed[1].clone())
    );
}

#[test]
fn a_slow_refresh_updates_the_next_choice_without_delaying_the_first_photo() {
    let f = Fixture::new(&["a.jpg", "b.jpg"]);
    fs::write(f.store.photo_path(&f.items[1].link), b"cached photo").unwrap();
    assert_eq!(f.prefetch().unwrap(), f.items[1]);
    f.feed(&f.items, 0);
    let store = f.restart();
    let (items, item) = runtime().block_on(async {
        tokio::time::timeout(
            Duration::from_secs(1),
            store.playback(None, None, false, false, &HashSet::new()),
        )
        .await
        .unwrap()
    });
    let current = item.unwrap();
    assert_eq!(current, f.items[1]);
    store.commit(&items, &current);
    let refreshed = vec![Item {
        link: format!("{}/new.jpg", store.cfg.server),
        ..Item::default()
    }];
    let next = refreshed[0].clone();
    let job =
        runtime().spawn(async move { store.prefetch(&current, false, &HashSet::new()).await });
    // Hold back the response until we have checked what the viewer sees.
    let (mut server, _) = request(&f.listener, "assets");
    assert_eq!(f.store.history().last, f.items[1].link);
    respond(&mut server, &serde_json::to_vec(&refreshed).unwrap());
    respond(&mut request(&f.listener, "new.jpg").0, b"next photo");
    assert_eq!(runtime().block_on(job).unwrap(), Some(next.clone()));
    let (list, selection) = runtime().block_on(f.store.playback(
        None,
        Some(&f.items[1]),
        false,
        false,
        &HashSet::new(),
    ));
    assert_eq!(list, refreshed);
    assert_eq!(selection, Some(next));
}

#[test]
fn cancelling_a_stalled_photo_drops_the_partial_file() {
    let f = Fixture::new(&["a.jpg", "b.jpg"]);
    let store = f.store.clone();
    let item = f.items[0].clone();
    let job = runtime().spawn(async move { store.prefetch(&item, false, &HashSet::new()).await });
    let (mut socket, _) = request(&f.listener, "b.jpg");
    socket
        .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 5000\r\n\r\nincomplete")
        .unwrap();
    let partial = || {
        fs::read_dir(&f.store.cache)
            .unwrap()
            .flatten()
            .any(|file| file.path().extension().is_some_and(|ext| ext == "part"))
    };
    for _ in 0..100 {
        if partial() {
            break;
        }
        thread::sleep(Duration::from_millis(10));
    }
    assert!(partial());
    job.abort();
    assert!(runtime().block_on(job).unwrap_err().is_cancelled());
    assert!(!partial());
    assert!(!f.store.next.exists());
    assert!(!f.store.ready(&f.items[1]));
}

#[test]
fn a_late_download_cannot_replace_the_choice_of_a_newer_session() {
    let f = Fixture::new(&["a.jpg", "b.jpg"]);
    let older = f.store.clone();
    let first = f.items[0].clone();
    let pending =
        runtime().spawn(async move { older.prefetch(&first, false, &HashSet::new()).await });
    let (mut response, _) = request(&f.listener, "b.jpg");
    let newer = f.restart();
    newer.commit(&f.items, &f.items[1]);
    fs::write(newer.photo_path(&f.items[0].link), b"cached").unwrap();
    assert_eq!(
        runtime().block_on(newer.prefetch(&f.items[1], false, &HashSet::new())),
        Some(f.items[0].clone())
    );
    respond(&mut response, b"late photo");
    assert_eq!(runtime().block_on(pending).unwrap(), None);
    let prepared: Prepared = read(&newer.next).unwrap();
    assert_eq!(prepared.link, f.items[0].link);
    assert_eq!(prepared.after, f.items[1].link);
}

#[test]
fn refresh_drops_removed_choice_and_failed_download_cannot_publish() {
    let f = Fixture::new(&["a.jpg", "b.jpg"]);
    f.feed(&f.items, 0);
    let mut changed = f.items.clone();
    changed[1].link = format!("{}/replacement.jpg", f.store.cfg.server);
    let response = serde_json::to_vec(&changed).unwrap();
    let server = f.server(move |listener| {
        respond(&mut request(&listener, "assets").0, &response);
        let (mut socket, _) = request(&listener, "replacement.jpg");
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 100\r\n\r\nshort")
            .unwrap();
    });
    assert_eq!(f.prefetch(), None);
    server.join().unwrap();
    assert_eq!(f.store.cached_feed().unwrap().value, changed);
    assert!(!f.store.next.exists());
    assert!(!f.store.ready(&changed[1]));
    assert_eq!(fs::read_dir(&f.store.cache).unwrap().count(), 1);
}

const MIB: usize = 1024 * 1024;
const PAGE: usize = MIB / 4;

fn send_range(listener: &TcpListener, total: usize, start: usize, end: usize) {
    let (mut socket, headers) = request(listener, "b.mp4");
    assert!(
        headers.contains(&format!("range: bytes={start}-{}", end - 1)),
        "{headers}"
    );
    let stop = end.min(total);
    let n = stop - start;
    write!(socket, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{}/{total}\r\nContent-Length: {n}\r\nConnection: close\r\n\r\n", stop - 1).unwrap();
    socket.write_all(&vec![(start / PAGE) as u8; n]).unwrap();
}

#[test]
fn caches_only_head_and_aligned_tail_then_repairs_one_evicted_page() {
    let f = Fixture::new(&["a.jpg", "b.mp4"]);
    let total = 9 * MIB + 123;
    let tail = 8 * MIB + PAGE;
    let server = f.server(move |listener| {
        for start in [0, MIB, 2 * MIB, 3 * MIB, tail] {
            send_range(&listener, total, start, start + MIB);
        }
    });
    assert_eq!(f.prefetch().unwrap(), f.items[1]);
    server.join().unwrap();
    let restarted = f.restart();
    let link = &f.items[1].link;
    assert!(restarted.video_ready(link));
    let files = fs::read_dir(restarted.cache.join("video")).unwrap();
    let bytes: u64 = files
        .map(|e| e.unwrap().metadata().unwrap().len() - 8)
        .sum();
    assert_eq!(bytes, (4 * MIB + total - tail) as u64);
    let stream = restarted.stream(link);
    assert_eq!(stream.size(), Some(total as u64));
    let mut byte = [0];
    assert_eq!(stream.read_at((total - 1) as u64, &mut byte), Some(1));
    assert_eq!(byte[0], (tail / PAGE) as u8);
    stream.cancel();
    let missing = restarted
        .cache
        .join("video")
        .join(format!("{}-{PAGE}", digest(link)));
    fs::remove_file(missing).unwrap();
    assert!(!restarted.video_ready(link));
    let repair = f.server(move |listener| send_range(&listener, total, PAGE, 2 * PAGE));
    assert!(f.prefetch().is_some());
    repair.join().unwrap();
}

#[test]
fn short_and_exact_budget_clips_have_no_overlap() {
    for total in [123, 4 * MIB + 123, 5 * MIB] {
        let f = Fixture::new(&["a.jpg", "b.mp4"]);
        let server = f.server(move |listener| {
            for start in (0..total).step_by(MIB) {
                let end = if start == 0 {
                    MIB
                } else {
                    (start + MIB).min(total.div_ceil(PAGE) * PAGE)
                };
                send_range(&listener, total, start, end);
            }
        });
        assert!(f.prefetch().is_some());
        server.join().unwrap();
        assert_eq!(
            fs::read_dir(f.store.cache.join("video")).unwrap().count(),
            total.div_ceil(PAGE)
        );
    }
}

#[test]
fn no_range_support_limits_the_body_and_unknown_length_is_not_published() {
    let f = Fixture::new(&["a.jpg", "b.mp4"]);
    let server = f.server(|listener| {
        let (mut socket, _) = request(&listener, "b.mp4");
        socket
            .write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\nunknown")
            .unwrap();
        drop(socket);
        let (mut socket, _) = request(&listener, "b.mp4");
        write!(
            socket,
            "HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",
            50 * MIB
        )
        .unwrap();
        socket.write_all(&vec![1; 5 * MIB]).unwrap();
    });
    assert!(f.prefetch().is_none());
    assert!(!f.store.next.exists());
    assert!(f.prefetch().is_some());
    server.join().unwrap();
    assert_eq!(
        fs::read_dir(f.store.cache.join("video")).unwrap().count(),
        20
    );
}
