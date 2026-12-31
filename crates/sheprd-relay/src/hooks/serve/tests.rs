use super::*;

#[test]
fn a_burst_of_trouble_is_one_line_that_counts_the_rest() {
    let quiet = Quiet::default();
    let start = Instant::now();
    assert_eq!(quiet.speak(start), Some(0));
    for _ in 0..40 {
        assert_eq!(quiet.speak(start + Duration::from_secs(1)), None);
    }
    assert_eq!(quiet.speak(start + LOG_EVERY), Some(40));
    assert_eq!(quiet.speak(start + LOG_EVERY * 2), Some(0));
}

#[test]
fn a_delivery_weighs_its_headers_and_query_beside_its_body() {
    let delivery = Delivery {
        token: String::new(),
        headers: vec![("x-large".into(), "v".repeat(16_000))],
        query: Some("a=1".into()),
        sender: None,
        received_at: 0,
    };
    assert_eq!(weight(&delivery, 2_000), 2_000 + 7 + 16_000 + 3);
    let lanes = Lanes::new(AT_ONCE, Guard::new(false, 0));
    let lane = lanes.enter(RouteId::from_bytes([1; 32])).unwrap();
    let held = std::iter::from_fn(|| lanes.room(&lane, weight(&delivery, 2_000)));
    // 18 KiB each, not the 16 that the smallest counts for.
    assert_eq!(held.collect::<Vec<_>>().len(), LANE_KIB / 18);
}
