use data::{Config, Store};
use std::{
    io::{Read, Write},
    net::TcpListener,
    sync::Arc,
    thread,
    time::{Duration, Instant},
};

fn check(partial: bool) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/clip.mp4", listener.local_addr().unwrap());
    let path = std::env::temp_dir().join(format!("ambient-stream-{}", rand::random::<u64>()));
    let store = Store::new(
        Config::default(),
        path.to_str().unwrap(),
        path.to_str().unwrap(),
    );
    let reader = store.stream(&url);
    let server = thread::spawn(move || {
        let body = (0..400_000).map(|i| (i % 251) as u8).collect::<Vec<_>>();
        for start in [0, 262144] {
            let (mut client, _) = listener.accept().unwrap();
            let mut req = [0; 4096];
            let n = client.read(&mut req).unwrap();
            let text = String::from_utf8_lossy(&req[..n]).to_ascii_lowercase();
            assert!(text.contains(&format!("range: bytes={start}-")));
            let end = (start + 262144).min(body.len());
            let bytes = if partial {
                write!(
                    client,
                    "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes {start}-{}/400000\r\n",
                    end - 1
                )
                .unwrap();
                &body[start..end]
            } else {
                write!(client, "HTTP/1.1 200 OK\r\n").unwrap();
                &body[..]
            };
            write!(
                client,
                "Content-Length: {}\r\nConnection: close\r\n\r\n",
                bytes.len()
            )
            .unwrap();
            let _ = client.write_all(bytes);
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
fn stop_interrupts_network() {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/clip.mp4", listener.local_addr().unwrap());
    let path = std::env::temp_dir().join(format!("ambient-cancel-{}", rand::random::<u64>()));
    let store = Store::new(
        Config::default(),
        path.to_str().unwrap(),
        path.to_str().unwrap(),
    );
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
