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

    // Only the image in the viewport gets a lookup. Scroll back to A, then
    // return to B before the pending remote requests go out.
    let style = MathStyle::of(&Theme::default(), &Config::default().terminal);
    for (entry, expected) in [(EntryId(3), vis_b), (EntryId(1), vis_a1)] {
        prepared.visuals.begin_frame();
        prepared.request_visible(entry, false);
        let mut jobs = prepared.visuals.jobs(&style);
        assert_eq!(jobs.len(), 1);
        let job = jobs.pop().unwrap();
        assert_eq!(job.id, expected);
        let (id, ticket, out) = job.run_with_cache(Some(&cache));
        assert!(!prepared.visuals.finish(id, ticket, out));
        assert!(matches!(prepared.visuals.shown(id), Shown::Pending));
    }

    prepared.visuals.begin_frame();
    prepared.request_visible(EntryId(3), false);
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
    assert_eq!(session.media_in_flight(), 1);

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
    assert_eq!(session.media_in_flight(), 0);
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
    assert!(fresh.visuals.jobs(&style).is_empty());
    fresh.request_visible(EntryId(1), false);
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

#[test]
fn temporary_load_media_refusal_backs_off_and_retries_while_unsupported_fails() {
    use sheprd_chat_protocol::Rejection;
    use std::time::{Duration, Instant};

    let mut session = Session::default();
    session.begin();
    session.receive(welcome()).unwrap();
    let media_id = "a".repeat(64);
    let now = Instant::now();

    let ClientMessage::Command {
        id: cmd1,
        command: Command::LoadMedia { .. },
    } = session.request_media_at(&media_id, now).unwrap()
    else {
        panic!("expected LoadMedia");
    };

    // Temporary refusal (e.g. server per-second MediaBudget): must NOT emit a
    // permanent `(media_id, None)` failure, and must back off briefly before retry.
    assert!(
        !session
            .receive(ServerMessage::Ack {
                id: cmd1,
                rejected: Some(Rejection::Other),
            })
            .unwrap()
    );
    assert!(session.take_received_media().is_empty());
    assert!(
        session
            .request_media_at(&media_id, Instant::now())
            .is_none()
    );

    // After backoff elapses, the same media_id can be retried cleanly.
    let later = Instant::now() + Duration::from_millis(400);
    let ClientMessage::Command {
        id: cmd2,
        command: Command::LoadMedia { .. },
    } = session.request_media_at(&media_id, later).unwrap()
    else {
        panic!("expected retried LoadMedia");
    };

    // Permanent refusal (Unsupported) emits `(media_id, None)` so the visual fails cleanly.
    assert!(
        session
            .receive(ServerMessage::Ack {
                id: cmd2,
                rejected: Some(Rejection::Unsupported),
            })
            .unwrap()
    );
    assert_eq!(session.take_received_media(), vec![(media_id, None)]);
}

#[test]
fn busy_remote_media_queue_defers_excess_pictures_instead_of_failing_them() {
    use crate::chat::visual::{MAX_PENDING_REMOTE_MEDIA, Output, Visuals};
    use sheprd_chat_protocol::ImageType;

    let style = MathStyle::of(&Theme::default(), &Config::default().terminal);
    let mut visuals = Visuals::default();
    let mut ids = Vec::with_capacity(MAX_PENDING_REMOTE_MEDIA + 2);
    for i in 0..MAX_PENDING_REMOTE_MEDIA + 2 {
        let media_id = format!("{i:064x}");
        let lazy = Image::lazy_ref(ImageType::Png, media_id.clone(), Some(64)).unwrap();
        let vis = visuals.want_image(&lazy);
        ids.push((media_id, vis));
    }

    for (_, id) in ids.iter().take(MAX_PENDING_REMOTE_MEDIA) {
        visuals.mark_image_visible(*id);
    }
    // Fill `needs_remote` to capacity by completing cache misses. Any extra
    // in-flight lookups finishing once capacity is reached must re-queue instead
    // of failing with `Error::MediaUnavailable`.
    while visuals.pending_remote_media().len() < MAX_PENDING_REMOTE_MEDIA {
        let jobs = visuals.jobs(&style);
        assert!(!jobs.is_empty());
        for job in jobs {
            let (media_id, _) = ids
                .iter()
                .find(|(_, vis)| *vis == job.id)
                .expect("known visual")
                .clone();
            let changed = visuals.finish(
                job.id,
                job.ticket,
                Ok(Output::LazyMediaMiss {
                    kind: ImageType::Png,
                    media_id,
                }),
            );
            assert!(!changed);
        }
    }
    assert_eq!(
        visuals.pending_remote_media().len(),
        MAX_PENDING_REMOTE_MEDIA
    );

    visuals.begin_frame();
    // Every remaining off-screen visual stays Pending (never MediaUnavailable)
    // and `jobs()` does not busy-spin while `needs_remote` is full.
    for (_, vis) in &ids {
        assert!(matches!(visuals.shown(*vis), Shown::Pending));
    }
    assert!(
        visuals.jobs(&style).is_empty(),
        "off-screen lookups must wait while remote queue is full"
    );

    // Pick a deferred visual (not yet in `needs_remote`), mark it on-screen,
    // and verify it runs and displaces an off-screen entry.
    let pending_set: std::collections::HashSet<String> =
        visuals.pending_remote_media().into_iter().collect();
    let (visible_media, visible_vis) = ids
        .iter()
        .find(|(media_id, _)| !pending_set.contains(media_id))
        .expect("at least one deferred visual")
        .clone();
    visuals.mark_image_visible(visible_vis);
    let visible_jobs = visuals.jobs(&style);
    assert_eq!(visible_jobs.len(), 1);
    assert_eq!(visible_jobs[0].id, visible_vis);
    assert!(!visuals.finish(
        visible_jobs[0].id,
        visible_jobs[0].ticket,
        Ok(Output::LazyMediaMiss {
            kind: ImageType::Png,
            media_id: visible_media.clone(),
        }),
    ));
    let pending = visuals.pending_remote_media();
    assert_eq!(pending.len(), MAX_PENDING_REMOTE_MEDIA);
    assert_eq!(pending[0], visible_media);

    // Delivering one remote image frees a slot and lets the deferred visuals run.
    let (png, _, _) = png_image(2, 2, [9, 8, 7, 255]);
    assert!(visuals.deliver_remote_media(&visible_media, png));
    assert_eq!(
        visuals.pending_remote_media().len(),
        MAX_PENDING_REMOTE_MEDIA - 1
    );
    let deferred = ids
        .iter()
        .find(|(media_id, _)| !pending.contains(media_id))
        .unwrap();
    visuals.mark_image_visible(deferred.1);
    let resumed_jobs = visuals.jobs(&style);
    assert!(
        resumed_jobs.len() >= 2,
        "delivering one image must wake both its decode job and deferred lookups"
    );
    for (_, vis) in &ids {
        assert!(!matches!(visuals.shown(*vis), Shown::Failed(_)));
    }
}

#[test]
fn hidden_and_scrolled_images_release_pixels_then_reload_on_demand() {
    use crate::chat::visual::Visuals;
    use std::time::{Duration, Instant};
    let dir = tempfile::tempdir().unwrap();
    let cache = MediaCache::new(dir.path().join("media"), 1024 * 1024);
    let (full, bytes, key) = png_image(64, 48, [2, 5, 9, 255]);
    assert!(cache.put(&key, &bytes));
    let style = MathStyle::of(&Theme::default(), &Config::default().terminal);
    let mut visuals = Visuals::default();
    let id = visuals.want_image(&full.to_lazy_ref().unwrap());
    let mut now = Instant::now();
    for shown in [true, false] {
        visuals.begin_frame();
        assert!(visuals.browsable(id));
        assert!(visuals.jobs(&style).is_empty());
        visuals.mark_image_visible(id);
        let job = visuals.jobs(&style).pop().unwrap();
        let (item, ticket, result) = job.run_with_cache(Some(&cache));
        assert!(visuals.finish(item, ticket, result));
        let Shown::Ready(drawn) = visuals.shown(id) else {
            panic!("cache miss")
        };
        assert_eq!(visuals.evicted_size(id), None);
        let texture = Arc::downgrade(&drawn.texture);
        for _ in 0..3 {
            now += Duration::from_secs(10);
            visuals.trim_images(now, true);
            assert!(visuals.take_released().is_empty());
        }
        if shown {
            visuals.begin_frame();
        }
        now += Duration::from_secs(10);
        visuals.trim_images(now, shown);
        assert!(matches!(visuals.shown(id), Shown::Ready(_)));
        visuals.trim_images(now + Duration::from_secs(5), shown);
        assert_eq!(visuals.take_released().len(), 1);
        assert!(texture.upgrade().is_none());
        assert_eq!(visuals.evicted_size(id), Some((64., 48.)));
        assert!(matches!(visuals.shown(id), Shown::Pending));
        assert!(visuals.pending_remote_media().is_empty());
    }
}
