//! Frames read off an open session, however the bytes arrive.

use super::*;
use tokio::io::AsyncWriteExt as _;

#[tokio::test]
async fn frames_cut_anywhere_read_whole() {
    let (mut near, mut far) = tokio::io::duplex(64);
    let messages = vec![
        Message::Ping,
        Message::Roster(vec![(MemberId([3; 32]), 1), (MemberId([4; 32]), 0)]),
        Message::Ops {
            ops: vec![vec![7; 300]],
            last: true,
        },
        Message::Pong,
    ];
    let bytes: Vec<u8> = messages
        .iter()
        .flat_map(|message| message.frame().unwrap())
        .collect();
    let writer = tokio::spawn(async move {
        // Three bytes at a time: every frame arrives in pieces.
        for piece in bytes.chunks(3) {
            far.write_all(piece).await.unwrap();
        }
    });
    let mut frames = Frames::default();
    for message in messages {
        assert_eq!(frames.next(&mut near).await, Some(message));
    }
    writer.await.unwrap();
    assert_eq!(frames.next(&mut near).await, None);
}

#[tokio::test]
async fn a_frame_over_its_bound_ends_the_session() {
    let (mut near, mut far) = tokio::io::duplex(64);
    let length = u32::try_from(MAX_CHECKPOINT_FRAME + 1).unwrap();
    far.write_all(&length.to_be_bytes()).await.unwrap();
    let mut frames = Frames::default();
    assert_eq!(frames.next(&mut near).await, None);
}

#[tokio::test]
async fn a_frame_that_does_not_read_ends_the_session() {
    let (mut near, mut far) = tokio::io::duplex(64);
    far.write_all(&[0, 0, 0, 1, 99]).await.unwrap();
    let mut frames = Frames::default();
    assert_eq!(frames.next(&mut near).await, None);
}

/// A full `Ops` frame, larger than the test pipes buffer.
fn large_frame() -> Message {
    Message::Ops {
        ops: vec![vec![7; 4096]],
        last: true,
    }
}

#[tokio::test(start_paused = true)]
async fn a_side_that_stops_reading_ends_the_writer_without_stalling_reads() {
    let (near, mut far) = tokio::io::duplex(64);
    let (mut reader, mut writer) = tokio::io::split(near);
    let (outbox, queued) = mpsc::channel(OUTBOX);
    let outbox = Outbox(outbox);
    assert!(outbox.queue(large_frame()));
    // The far side never reads, so the write stalls, yet what it sends
    // still reads on this side meanwhile.
    let drained = tokio::spawn(async move { drain(queued, &mut writer).await });
    far.write_all(&Message::Ping.frame().unwrap())
        .await
        .unwrap();
    let mut frames = Frames::default();
    assert_eq!(frames.next(&mut reader).await, Some(Message::Ping));
    // The stalled write gives up at its deadline instead of holding the
    // session open.
    tokio::time::timeout(SILENCE * 2, drained)
        .await
        .expect("the writer gives up")
        .unwrap();
    drop(far);
}

#[test]
fn a_full_outbox_ends_the_session() {
    let (outbox, _queued) = mpsc::channel(OUTBOX);
    let outbox = Outbox(outbox);
    for _ in 0..OUTBOX {
        assert!(outbox.queue(Message::Ping));
    }
    assert!(!outbox.queue(Message::Ping));
}
