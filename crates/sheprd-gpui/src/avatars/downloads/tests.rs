#![allow(clippy::expect_used)]
use super::*;

const URL: &str = "https://github.com/owner.png?size=48";

fn local(cwd: &str) -> Checkout<String> {
    Checkout::Local(cwd.to_owned())
}

#[test]
fn a_failed_download_is_tried_again_for_every_checkout_waiting_on_it() {
    let (requests, network) = mpsc::sync_channel(4);
    let (updated, results) = mpsc::sync_channel(4);
    let image = Arc::new(Image::empty());
    let fetched = image.clone();
    for cwd in ["/a", "/b"] {
        requests
            .send((local(cwd), URL.to_owned()))
            .expect("queue request");
    }
    let worker = std::thread::spawn(move || {
        let mut tries = 0;
        run(&network, &updated, Duration::from_millis(20), |url| {
            assert_eq!(url, URL);
            tries += 1;
            (tries > 2).then(|| fetched.clone())
        });
        tries
    });
    let mut shown = Vec::new();
    for _ in 0..2 {
        let (checkout, lookup) = results
            .recv_timeout(Duration::from_secs(5))
            .expect("the picture arrives without a new request");
        assert!(matches!(lookup, Ok(Some(got)) if Arc::ptr_eq(&got, &image)));
        shown.push(checkout);
    }
    assert_eq!(shown, [local("/a"), local("/b")]);
    // Once downloaded, another checkout of the owner needs no download.
    requests
        .send((local("/c"), URL.to_owned()))
        .expect("queue request");
    let (checkout, _) = results
        .recv_timeout(Duration::from_secs(5))
        .expect("shared picture");
    assert_eq!(checkout, local("/c"));
    drop(requests);
    assert_eq!(worker.join().expect("worker ends with its senders"), 3);
}

#[test]
fn failures_wait_longer_each_time_up_to_the_limit() {
    let first = Duration::from_secs(60);
    let mut owners = HashMap::new();
    assert!(ask(&mut owners, local("/a"), URL.to_owned(), first, |_| None).is_none());
    // A second checkout waits with the first rather than downloading at once.
    let early = ask(&mut owners, local("/b"), URL.to_owned(), first, |_| {
        panic!("not due yet")
    });
    assert!(early.is_none());
    let mut due = owners[URL].retry_at().expect("failed");
    let before = due - Duration::from_millis(1);
    assert!(retry(&mut owners, before, |_| panic!("not due yet")).is_none());
    for minutes in [2, 4, 8, 15, 15] {
        assert!(retry(&mut owners, due, |_| None).is_none());
        let next = owners[URL].retry_at().expect("failed again");
        assert_eq!(next - due, Duration::from_secs(minutes * 60));
        due = next;
    }
}
