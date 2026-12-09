use super::*;
use crate::{
    chat::{
        prepared::{Body, Prepared},
        session::Session,
        visual::{Error as VisualError, MathStyle, Shown, media_cache::MediaCache},
    },
    config::{Config, Theme},
};
use base64::Engine as _;
use sheprd_chat_protocol::{
    Author, Command, Image, Rejection, Tool, ToolContent, ToolKind, ToolStatus, sha256_hex,
};
use std::{io::Cursor as IoCursor, time::SystemTime};

fn png_image(width: u32, height: u32, color: [u8; 4]) -> (Image, Vec<u8>, String) {
    let mut bytes = Vec::new();
    image::RgbaImage::from_pixel(width, height, image::Rgba(color))
        .write_to(&mut IoCursor::new(&mut bytes), image::ImageFormat::Png)
        .unwrap();
    let media_id = sha256_hex(&bytes);
    let data = base64::engine::general_purpose::STANDARD.encode(&bytes);
    let image = Image::new("image/png", data).unwrap();
    (image, bytes, media_id)
}

#[test]
fn media_cache_hit_miss_eviction_and_path_safety() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("media");
    let (_, bytes_a, id_a) = png_image(4, 4, [200, 10, 10, 255]);
    let (_, bytes_b, id_b) = png_image(5, 5, [10, 200, 10, 255]);
    let (_, bytes_c, id_c) = png_image(6, 6, [10, 10, 200, 255]);

    // Tight cap that holds at most two of these PNGs.
    let cap = (bytes_a.len() + bytes_b.len() + 4) as u64;
    let cache = MediaCache::new(root.clone(), cap);

    assert!(cache.get(&id_a).is_none());
    assert!(cache.put(&id_a, &bytes_a));
    assert_eq!(cache.get(&id_a).as_deref(), Some(bytes_a.as_slice()));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt as _;
        let dir_mode = std::fs::metadata(&root).unwrap().permissions().mode() & 0o777;
        assert_eq!(dir_mode, 0o700);
        let blob_mode = std::fs::metadata(root.join(format!("{id_a}.blob")))
            .unwrap()
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(blob_mode, 0o600);
    }

    // Path traversal, uppercase hex, and malformed IDs are strictly refused.
    for bad in [
        "../outside",
        "/etc/passwd",
        "a/b",
        &id_a.to_ascii_uppercase(),
        "short",
    ] {
        assert!(!cache.put(bad, &bytes_a), "put should reject {bad:?}");
        assert!(cache.get(bad).is_none(), "get should reject {bad:?}");
    }

    // Digest mismatch is rejected on put and purged on corrupt get.
    assert!(!cache.put(&id_b, &bytes_a));
    assert!(cache.get(&id_b).is_none());
    let corrupt_path = root.join(format!("{id_b}.blob"));
    std::fs::write(&corrupt_path, &bytes_a).unwrap();
    assert!(cache.get(&id_b).is_none());
    assert!(
        !corrupt_path.exists(),
        "corrupt blob should be unlinked on failed digest check"
    );

    // Put B, backdate B older than A, then put C -> B is evicted (LRU) while A and C stay.
    assert!(cache.put(&id_b, &bytes_b));
    let older = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
    let newer = SystemTime::UNIX_EPOCH + Duration::from_secs(2_000_000);
    std::fs::OpenOptions::new()
        .write(true)
        .open(root.join(format!("{id_b}.blob")))
        .unwrap()
        .set_modified(older)
        .unwrap();
    std::fs::OpenOptions::new()
        .write(true)
        .open(root.join(format!("{id_a}.blob")))
        .unwrap()
        .set_modified(newer)
        .unwrap();
    assert!(cache.put(&id_c, &bytes_c));

    assert!(
        cache.get(&id_b).is_none(),
        "oldest blob B should be evicted"
    );
    assert_eq!(cache.get(&id_a).as_deref(), Some(bytes_a.as_slice()));
    assert_eq!(cache.get(&id_c).as_deref(), Some(bytes_c.as_slice()));
}

#[test]
fn lazy_image_pipeline_caches_deduplicates_and_prioritizes_visible() {
    let dir = tempfile::tempdir().unwrap();
    let cache = MediaCache::new(dir.path().join("media"), 1024 * 1024);
    let (full_a, _, id_a) = png_image(2, 2, [200, 30, 30, 255]);
    let (full_b, _, id_b) = png_image(3, 3, [30, 200, 30, 255]);
    let lazy_a = full_a.to_lazy_ref().unwrap();
    let lazy_b = full_b.to_lazy_ref().unwrap();

    // Two occurrences of image A (EntryKind::Image + ToolContent::Image) and
    // one occurrence of image B.
    let mut transcript = Transcript::new("Claude");
    transcript.entries = vec![
        Entry {
            id: EntryId(1),
            kind: EntryKind::Image {
                author: Author::Agent,
                image: lazy_a.clone(),
                caption: None,
            },
        },
        Entry {
            id: EntryId(2),
            kind: EntryKind::Tool(Tool {
                call_id: "c1".into(),
                content: vec![ToolContent::Image { image: lazy_a }],
                kind: ToolKind::Execute,
                locations: Vec::new(),
                parent: None,
                started_ms: None,
                status: ToolStatus::Completed,
                title: "Shot".into(),
            }),
        },
        Entry {
            id: EntryId(3),
            kind: EntryKind::Image {
                author: Author::Agent,
                image: lazy_b,
                caption: None,
            },
        },
    ];

    let mut prepared = Prepared::default();
    let keys = vec![(EntryId(1), 1), (EntryId(2), 1), (EntryId(3), 1)];
    prepared.update(&transcript, &keys);

    let Body::Image(vis_a1) = *prepared.body(EntryId(1)).unwrap() else {
        panic!("expected image body");
    };
    let Body::Tool(ref tool_summary) = *prepared.body(EntryId(2)).unwrap() else {
        panic!("expected tool body");
    };
    let Body::Image(vis_b) = *prepared.body(EntryId(3)).unwrap() else {
        panic!("expected image body");
    };
    assert_eq!(
        vis_a1, tool_summary.images[0],
        "identical lazy media shares VisualId"
    );
    assert_ne!(
        vis_a1, vis_b,
        "distinct lazy media must have distinct VisualIds"
    );

    // Mark entry 3 (image B) as visible in the viewport.
    prepared.visuals.begin_frame();
    prepared.request_visible(EntryId(3), false);

    // Run local blob cache lookup jobs: both miss on cold cache.
    let style = MathStyle::of(&Theme::default(), &Config::default().terminal);
    let jobs = prepared.visuals.jobs(&style);
    assert_eq!(jobs.len(), 2);
    // Visible image B is scheduled first.
    assert_eq!(jobs[0].id, vis_b);
    for job in jobs {
        let (id, ticket, out) = job.run_with_cache(Some(&cache));
        assert!(!prepared.visuals.finish(id, ticket, out));
        assert!(matches!(prepared.visuals.shown(id), Shown::Pending));
    }

    // Pending remote media prioritizes visible image B ahead of off-screen A.
    let pending = prepared.visuals.pending_remote_media();
    assert_eq!(pending, vec![id_b.clone(), id_a.clone()]);

    // Session deduplicates in-flight LoadMedia requests.
    let mut session = Session::default();
    session.begin();
    session.receive(welcome()).unwrap();
    let msg_b = session.request_media(&id_b).expect("first LoadMedia sent");
    let ClientMessage::Command {
        id: cmd_b,
        command: Command::LoadMedia { id: req_b },
    } = msg_b
    else {
        panic!("expected LoadMedia");
    };
    assert_eq!(req_b, id_b);
    assert!(
        session.request_media(&id_b).is_none(),
        "duplicate in-flight LoadMedia must be deduplicated"
    );
    assert_eq!(session.in_flight_media_count(), 1);

    // Delivering mismatched bytes for B fails with MediaMismatch without poisoning cache.
    assert!(prepared.visuals.deliver_remote_media(&id_b, full_a.clone()));
    let jobs = prepared.visuals.jobs(&style);
    assert_eq!(jobs.len(), 1);
    let (id, ticket, out) = jobs
        .into_iter()
        .next()
        .unwrap()
        .run_with_cache(Some(&cache));
    assert!(prepared.visuals.finish(id, ticket, out));
    assert!(matches!(
        prepared.visuals.shown(vis_b),
        Shown::Failed(VisualError::MediaMismatch)
    ));
    assert!(
        cache.get(&id_b).is_none(),
        "mismatched bytes must not be cached"
    );

    // Server answers LoadMedia for A with valid bytes -> decodes AND writes disk cache.
    let msg_a = session.request_media(&id_a).unwrap();
    let ClientMessage::Command { id: cmd_a, .. } = msg_a else {
        panic!("expected LoadMedia");
    };
    session
        .receive(ServerMessage::Media {
            id: cmd_a,
            media_id: id_a.clone(),
            image: Some(full_a.clone()),
        })
        .unwrap();
    session
        .receive(ServerMessage::Ack {
            id: cmd_a,
            rejected: None,
        })
        .unwrap();
    let received = session.take_received_media();
    assert_eq!(received.len(), 1);
    assert_eq!(received[0].0, id_a);
    assert!(
        prepared
            .visuals
            .deliver_remote_media(&id_a, received[0].1.clone().unwrap())
    );
    let jobs = prepared.visuals.jobs(&style);
    assert_eq!(jobs.len(), 1);
    let (id, ticket, out) = jobs
        .into_iter()
        .next()
        .unwrap()
        .run_with_cache(Some(&cache));
    assert!(prepared.visuals.finish(id, ticket, out));
    assert!(matches!(prepared.visuals.shown(vis_a1), Shown::Ready(_)));
    assert!(
        cache.get(&id_a).is_some(),
        "verified bytes persisted to disk cache"
    );

    // Missing media / rejected LoadMedia ends pending state cleanly.
    session
        .receive(ServerMessage::Ack {
            id: cmd_b,
            rejected: Some(Rejection::Unsupported),
        })
        .unwrap();
    assert_eq!(session.in_flight_media_count(), 0);
    let rejected = session.take_received_media();
    assert_eq!(rejected, vec![(id_b, None)]);

    // A brand-new session/Prepared hits the local disk cache directly with zero LoadMedia.
    let mut fresh = Prepared::default();
    let mut single = Transcript::new("Claude");
    single.entries = vec![Entry {
        id: EntryId(1),
        kind: EntryKind::Image {
            author: Author::Agent,
            image: full_a.to_lazy_ref().unwrap(),
            caption: None,
        },
    }];
    fresh.update(&single, &[(EntryId(1), 1)]);
    let Body::Image(fresh_vis) = *fresh.body(EntryId(1)).unwrap() else {
        panic!("expected image");
    };
    let jobs = fresh.visuals.jobs(&style);
    assert_eq!(jobs.len(), 1);
    let (id, ticket, out) = jobs
        .into_iter()
        .next()
        .unwrap()
        .run_with_cache(Some(&cache));
    assert!(fresh.visuals.finish(id, ticket, out));
    assert!(matches!(fresh.visuals.shown(fresh_vis), Shown::Ready(_)));
    assert!(
        fresh.visuals.pending_remote_media().is_empty(),
        "disk cache hit must not queue any remote LoadMedia"
    );
}

#[test]
fn session_ignores_out_of_window_replace_on_slim_tail_snapshot() {
    let mut session = Session::default();
    session.begin();
    session.receive(welcome()).unwrap();
    let mut transcript = Transcript::new("Claude");
    transcript.truncated = true;
    transcript.entries = vec![agent(50, "tail")];
    session
        .receive(ServerMessage::Snapshot {
            cursor: cursor(1, 10),
            transcript: Box::new(transcript),
        })
        .unwrap();
    // An update for entry 10 (strictly older than the slim tail) advances the
    // cursor without failing `Transcript::apply`.
    let changed = session
        .receive(ServerMessage::Change {
            change: Change::Replace {
                entry: agent(10, "updated earlier"),
            },
            cursor: cursor(1, 11),
        })
        .unwrap();
    assert!(!changed);
    assert_eq!(session.since(), Some(cursor(1, 11)));
}
