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
