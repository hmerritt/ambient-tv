use data::*;
use std::collections::HashSet;

fn item(name: &str) -> Item {
    Item {
        link: format!("https://test.invalid/{name}"),
        ..Default::default()
    }
}
#[test]
fn production_config_must_have_a_real_feed() {
    for server in [
        "",
        "broken",
        "https://",
        "https://localhost",
        "http://cdn.example.org",
        "https://127.0.0.1:8765",
        "https://[::1]",
        "https://example.invalid",
        "https://cdn.example.org?query",
    ] {
        assert!(
            Config {
                server: server.into(),
                ..Default::default()
            }
            .validate_release()
            .is_err(),
            "{server}"
        );
    }
    let mut config = Config {
        rss: "https://example.org/rss?type=photos".into(),
        ..Default::default()
    };
    assert!(config.validate_release().is_ok());
    config.server = "http://127.0.0.1:8765".into();
    assert!(config.validate_release().is_err(), "server takes priority");
    config.server = "https://example.org/api".into();
    assert!(config.validate_release().is_ok());
    config.fixed_order = true;
    assert!(config.validate_release().is_err());
}

#[test]
fn release_validation_rejects_invalid_playback_and_analytics() {
    let mut config = Config {
        server: "https://example.org/api".into(),
        interval: 86_401,
        ..Default::default()
    };
    assert!(config.validate_release().is_err());
    config.interval = 120;
    config.decoders = 3;
    assert!(config.validate_release().is_err());
    config.decoders = 1;
    config.analytics = Some(Analytics {
        endpoint: "http://events.example.org".into(),
        domain: "example.org".into(),
    });
    assert!(config.validate_release().is_err());
    config.analytics.as_mut().unwrap().endpoint = "https://events.example.org".into();
    assert!(config.validate_release().is_ok());
    config.analytics.as_mut().unwrap().domain.clear();
    assert!(config.validate_release().is_err());
}
#[test]
fn atom_and_multiple_rss_links() {
    let atom = br#"<feed xmlns="http://www.w3.org/2005/Atom"><entry>
      <link rel="enclosure" href="https://example.org/skip"/>
      <title>Photo</title>
      <link href="https://example.org/a.jpg?q=1&amp;x=2"/>
      <summary>A &amp; B</summary><author><name>Tom</name></author></entry></feed>"#;
    let items = parse(atom, true).unwrap();
    assert_eq!(items[0].link, "https://example.org/a.jpg?q=1&x=2");
    assert_eq!(items[0].description, "A & B");
    assert_eq!(items[0].attribution, "Tom");
    let rss = br#"<rss><channel><item><link>https://example.org/a.jpg</link>
      <author>Tom</author><link>https://example.org/second.jpg</link><author>Bob</author></item>
      <item><link>http://example.org/unsafe.jpg</link></item></channel></rss>"#;
    let items = parse(rss, true).unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0].link, "https://example.org/a.jpg");
    assert_eq!(items[0].attribution, "Tom");
}
#[test]
fn expired_or_invalid_readings_are_hidden() {
    let mut w = Weather {
        expires: 20,
        temp: 10.,
        icon: "01d".into(),
    };
    assert!(w.fresh(19));
    assert!(!w.fresh(20));
    w.icon.clear();
    assert!(!w.fresh(19));
}
#[test]
fn json_validation() {
    assert!(parse(b"[]", false).is_none());
    assert!(parse(b"invalid", false).is_none());
    let items=parse(br#"[{},{"link":"file:///abc"},{"link":" https://test.invalid/a.MP4?auth=1 "},{"link":"https://test.invalid/a.MP4?auth=1"}]"#,false).unwrap();
    assert_eq!(items.len(), 1);
    assert!(items[0].video());
    assert!(item("a.Mp4#start").video());
    assert!(!item("a.jpg?q=.mp4").video());
}
#[test]
fn rss_and_entities() {
    let items=parse(br#"<rss xmlns:dc="dc"><channel><item><link>https://test.invalid/a.jpg</link><description>A &amp; B</description><dc:creator>Tom</dc:creator></item></channel></rss>"#,true).unwrap();
    assert_eq!(items[0].description, "A & B");
    assert_eq!(items[0].attribution, "Tom");
    assert!(parse(b"<rss><channel/></rss>", true).is_none());
}
#[test]
fn one_photo_bridges_all_videos() {
    let items = [
        item("one.mp4"),
        item("two.mp4"),
        item("three.mp4"),
        item("four.jpg"),
    ];
    for seed in 0..12 {
        let mut h = History::default();
        let mut prev = Some(&items[seed % 3]);
        h.record(&items, prev.unwrap());
        let mut videos = HashSet::from([&prev.unwrap().link]);
        for _ in 0..4 {
            let next = h
                .choose(&items, prev, true, false, &HashSet::new(), seed)
                .unwrap();
            assert_ne!(prev.unwrap().video(), next.video());
            if next.video() {
                videos.insert(&next.link);
            }
            h.record(&items, next);
            prev = Some(next);
        }
        assert_eq!(videos.len(), 3);
    }
}
#[test]
fn dual_decoder_prefers_unseen_photo_then_unseen_video() {
    let items = [item("v.mp4"), item("x.mp4"), item("y.mp4"), item("p.jpg")];
    let mut h = History::default();
    h.record(&items, &items[0]);
    let pick = |h: &History| {
        h.choose(&items, Some(&items[0]), false, false, &HashSet::new(), 0)
            .unwrap()
    };
    assert_eq!(pick(&h), &items[3]);
    h.record(&items, &items[3]);
    assert!(pick(&h).video());
}
#[test]
fn video_only_and_single_item() {
    let items = [item("a.mp4"), item("b.mp4")];
    let h = History::default();
    assert!(h
        .choose(&items, None, true, true, &HashSet::new(), 0)
        .is_none());
    assert!(h
        .choose(
            &items[..1],
            Some(&items[0]),
            true,
            false,
            &HashSet::new(),
            0
        )
        .is_none());
    assert_eq!(
        h.choose(&items, Some(&items[0]), true, false, &HashSet::new(), 0),
        Some(&items[1])
    );
}
#[test]
fn history_is_scoped_and_survives_restart() {
    let dir = std::env::temp_dir().join(format!("ambient-check-{}", rand::random::<u64>()));
    let path = dir.to_str().unwrap();
    let cfg = Config {
        server: "https://one.invalid".into(),
        ..Default::default()
    };
    let items = [item("a"), item("b")];
    let store = Store::new(cfg.clone(), path, path);
    store.commit(&items, &items[0]);
    let restored = Store::new(cfg, path, path);
    assert_eq!(
        restored.select(&items, None, false, false, &HashSet::new()),
        Some(items[1].clone())
    );
    for i in 0..8 {
        restored.commit(&items, &items[i % 2]);
        assert_eq!(
            restored
                .select(&items, None, false, false, &HashSet::new())
                .unwrap(),
            items[(i + 1) % 2]
        );
    }
    let other = Store::new(
        Config {
            rss: "https://two.invalid".into(),
            ..Default::default()
        },
        path,
        path,
    );
    other.commit(&items, &items[0]);
    assert_eq!(
        restored.select(&items, None, false, false, &HashSet::new()),
        Some(items[0].clone())
    );
    std::fs::remove_dir_all(dir).unwrap();
}
#[test]
fn benchmark_order_ignores_history_and_respects_exclusions() {
    let dir = std::env::temp_dir().join(format!("ambient-fixture-{}", rand::random::<u64>()));
    let path = dir.to_str().unwrap();
    let cfg = Config {
        server: "https://fixture.invalid".into(),
        fixed_order: true,
        ..Default::default()
    };
    let items = [item("a.mp4"), item("b.jpg")];
    let store = Store::new(cfg.clone(), path, path);
    store.commit(&items, &items[0]);
    let restarted = Store::new(cfg, path, path);
    let pick = |current, excluded| restarted.select(&items, current, false, false, &excluded);
    assert_eq!(pick(None, HashSet::new()), Some(items[0].clone()));
    assert_eq!(
        pick(Some(&items[0]), HashSet::new()),
        Some(items[1].clone())
    );
    assert_eq!(
        pick(None, HashSet::from([items[0].link.clone()])),
        Some(items[1].clone())
    );
    std::fs::remove_dir_all(dir).unwrap();
}

#[test]
fn icons_and_defaults() {
    assert_eq!(icon("04n"), "partly_cloudy");
    assert_eq!(icon("11d"), "thunderstorms");
    assert_eq!(icon("??"), "sunny_s_cloudy");
    let c: Config = serde_json::from_str(include_str!("../../../config/example.json")).unwrap();
    assert!(!c.fixed_order);
    assert!(c.analytics.is_none());
    assert_eq!(c.interval, 120);
}
