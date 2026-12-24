use data::{Config, Store};
use std::{
    io::{Read, Write},
    net::{TcpListener, TcpStream},
    path::PathBuf,
    sync::{mpsc, Arc},
    thread,
    time::{Duration, Instant},
};

const PAGE: usize = 256 * 1024;
const WAIT: Duration = Duration::from_secs(3);

fn fixture() -> (TcpListener, Store, String, PathBuf) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/clip.mp4", listener.local_addr().unwrap());
    let path = std::env::temp_dir().join(format!("ambient-stream-{}", rand::random::<u64>()));
    let store = Store::new(
        Config::default(),
        path.to_str().unwrap(),
        path.to_str().unwrap(),
    );
    (listener, store, url, path)
}

fn request(listener: &TcpListener, start: usize) -> TcpStream {
    let (mut client, _) = listener.accept().unwrap();
    client.set_read_timeout(Some(WAIT)).unwrap();
    let mut req = [0; 4096];
    let n = client.read(&mut req).unwrap();
    let text = String::from_utf8_lossy(&req[..n]).to_ascii_lowercase();
    assert!(text.contains(&format!("range: bytes={start}-{}", start + 4 * PAGE - 1)));
    client
}

fn partial_response(listener: &TcpListener, start: usize, len: usize, total: usize) -> TcpStream {
    let mut client = request(listener, start);
    write!(
        client,
        "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{}/{total}\r\nContent-Length: {len}\r\nConnection: close\r\n\r\n",
        start + len - 1
    ).unwrap();
    client
}

fn check(partial: bool) {
    let (listener, store, url, path) = fixture();
    let reader = store.stream(&url);
    let server = thread::spawn(move || {
        let body = (0..400_000).map(|i| (i % 251) as u8).collect::<Vec<_>>();
        if partial {
            // A server may cap a larger request at one complete page.
            for (i, bytes) in body.chunks(PAGE).enumerate() {
                partial_response(&listener, i * PAGE, bytes.len(), body.len())
                    .write_all(bytes)
                    .unwrap();
            }
        } else {
            let mut client = request(&listener, 0);
            write!(
                client,
                "HTTP/1.1 200 OK\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                body.len()
            )
            .unwrap();
            client.write_all(&body).unwrap();
        }
    });
    assert_eq!(reader.size(), Some(400000));
    let mut b = [0u8; 16];
    assert_eq!(reader.read_at(399991, &mut b), Some(9));
    assert_eq!(b[0], (399991 % 251) as u8);
    assert_eq!(reader.read_at(400000, &mut b), Some(0));
    server.join().unwrap();
    let offline = store.stream(&url);
    assert_eq!(offline.read_at(100, &mut b), Some(16));
    assert_eq!(b[0], 100);
    offline.cancel();
    assert_eq!(offline.read_at(1, &mut b), None);
    std::fs::remove_dir_all(path).unwrap();
}
#[test]
fn seek_partial_then_offline() {
    check(true)
}
#[test]
fn seek_full_then_offline() {
    check(false)
}

#[test]
fn ignored_range_skips_once_then_streams_past_the_requested_batch() {
    let (listener, store, url, path) = fixture();
    let reader = store.stream(&url);
    let server = thread::spawn(move || {
        let mut client = request(&listener, PAGE);
        // A single close-delimited response without a known length.
        client
            .write_all(b"HTTP/1.1 200 OK\r\nConnection: close\r\n\r\n")
            .unwrap();
        for i in 0..5 {
            client.write_all(&vec![i; PAGE]).unwrap();
        }
        client.write_all(&[5; 7]).unwrap();
    });
    let mut buf = [0; 16];
    for i in 1..5 {
        assert_eq!(reader.read_at((i * PAGE) as u64, &mut buf), Some(16));
        assert_eq!(buf, [i as u8; 16]);
    }
    assert_eq!(reader.read_at(5 * PAGE as u64, &mut buf), Some(7));
    assert_eq!(&buf[..7], &[5; 7]);
    assert_eq!(reader.size(), Some(5 * PAGE as u64 + 7));
    server.join().unwrap();
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn reads_ahead_while_playing_and_preserves_the_queue_during_tail_probe() {
    let (listener, store, url, path) = fixture();
    let reader = store.stream(&url);
    let (resume, paused) = mpsc::channel();
    let (started, next) = mpsc::channel();
    let total = 8 * PAGE + 32;
    let server = thread::spawn(move || {
        let mut first = partial_response(&listener, 0, 4 * PAGE, total);
        first.write_all(&vec![1; PAGE]).unwrap();
        // The extractor needs the first page before the whole range arrives.
        paused.recv_timeout(WAIT).unwrap();
        for i in 2..=4 {
            first.write_all(&vec![i; PAGE]).unwrap();
        }
        let mut second = partial_response(&listener, 4 * PAGE, 4 * PAGE, total);
        started.send(()).unwrap();
        // Simulate the extractor looking for the MP4 index during a slow transfer.
        partial_response(&listener, 8 * PAGE, 32, total)
            .write_all(&[9; 32])
            .unwrap();
        for i in 5..=8 {
            second.write_all(&vec![i; PAGE]).unwrap();
        }
    });

    assert_eq!(reader.size(), Some(total as u64));
    resume.send(()).unwrap();
    // No demand for page two yet. The second range must already be in flight.
    next.recv_timeout(WAIT).unwrap();
    let mut buf = [0; 16];
    assert_eq!(reader.read_at((total - 4) as u64, &mut buf), Some(4));
    assert_eq!(&buf[..4], &[9; 4]);
    for i in 0..8 {
        assert_eq!(reader.read_at((i * PAGE + 4) as u64, &mut buf), Some(16));
        assert_eq!(buf, [i as u8 + 1; 16]);
    }
    server.join().unwrap();
    reader.cancel();
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn seek_replaces_stalled_read_ahead() {
    let (listener, store, url, path) = fixture();
    let reader = store.stream(&url);
    let server = thread::spawn(move || {
        let mut first = partial_response(&listener, 0, 4 * PAGE, 10 * PAGE);
        first.write_all(&vec![1; PAGE]).unwrap();
        let mut seek = partial_response(&listener, 6 * PAGE, 4 * PAGE, 10 * PAGE);
        seek.write_all(&vec![7; PAGE]).unwrap();
        // Both the seek and subsequent cancellation close the unused bodies.
        for mut response in [first, seek] {
            match response.read(&mut [0]) {
                Ok(0) => {}
                Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => {}
                result => panic!("Expected closed connection, got {result:?}"),
            }
        }
    });
    let mut buf = [0; 1];
    assert_eq!(reader.read_at(0, &mut buf), Some(1));
    assert_eq!(buf, [1]);
    assert_eq!(reader.read_at(6 * PAGE as u64, &mut buf), Some(1));
    assert_eq!(buf, [7]);
    reader.cancel();
    server.join().unwrap();
    std::fs::remove_dir_all(path).unwrap();
}

#[test]
fn stop_interrupts_network() {
    let (listener, store, url, path) = fixture();
    let reader = Arc::new(store.stream(&url));
    let clone = reader.clone();
    let pending = thread::spawn(move || clone.size());
    let (_stalled, _) = listener.accept().unwrap();
    let start = Instant::now();
    reader.cancel();
    assert_eq!(pending.join().unwrap(), None);
    assert!(start.elapsed() < Duration::from_secs(1));
    std::fs::remove_dir_all(path).unwrap();
}
