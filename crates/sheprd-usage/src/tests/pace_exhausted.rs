use super::*;

#[test]
fn a_used_up_quota_says_it_ran_out() {
    let now = at(1_000_000);
    let window = |used| Window::new(Kind::Weekly, used, Some(now + WEEK / 2), Some(WEEK));
    for used in [100_f32, 130.] {
        let pace = window(used.into()).pace(now).unwrap();
        assert_eq!(pace.describe(used), "Ran out");
    }
    let pace = window(99.).pace(now).unwrap();
    assert!(pace.describe(99.).contains("in deficit"));
}

#[test]
fn a_projection_extends_the_rate_so_far_to_the_reset() {
    let now = at(1_000_000);
    // Half the week gone, a third used: two thirds by the reset.
    let half = Window::new(Kind::Weekly, 100. / 3., Some(now + WEEK / 2), Some(WEEK));
    assert!((half.projected(now).unwrap() - 200. / 3.).abs() < 0.01);
    // Over the rate, the projection passes 100.
    let fast = Window::new(Kind::Weekly, 80., Some(now + WEEK / 2), Some(WEEK));
    assert!((fast.projected(now).unwrap() - 160.).abs() < 0.01);
    // Too early to judge, or a window of unknown length.
    let fresh = Window::new(Kind::Weekly, 5., Some(now + WEEK), Some(WEEK));
    assert_eq!(fresh.projected(now), None);
    let named = Window::new(Kind::Session, 5., Some(now + WEEK / 2), None);
    assert_eq!(named.projected(now), None);
}
