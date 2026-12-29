use super::*;
use gpui::size;

const STEP: Step = Step {
    right: 160.,
    bottom: 40.,
    reach: 112.,
};

fn card(left: f32) -> SteppedCard {
    SteppedCard {
        left,
        top: 6.,
        right: 800.,
        bottom: 594.,
        radius: 10.5,
        step: Some(STEP),
    }
}

/// The outline is one closed line: each corner starts on the straight edge
/// the one before it ended on.
fn joined(card: SteppedCard) {
    let corners = card.corners();
    for (index, corner) in corners.iter().enumerate() {
        let next = &corners[(index + 1) % corners.len()];
        let level = (corner.to.0 - next.from.0).abs() < 0.001;
        let upright = (corner.to.1 - next.from.1).abs() < 0.001;
        assert!(level || upright, "{card:?}: {corner:?} then {next:?}");
    }
}

#[test]
fn past_the_controls_it_is_a_plain_rounded_card() {
    for left in [160., 200., 262.] {
        let card = card(left);
        assert_eq!(card.corners().len(), 4);
        assert_eq!(card.upper_left(), left);
        joined(card);
    }
}

#[test]
fn the_upper_edge_stops_at_the_controls_while_the_lower_one_slides_on() {
    for left in [159., 120., 80., 48.] {
        let card = card(left);
        assert_eq!(card.upper_left(), 160.);
        let corners = card.corners();
        assert_eq!(corners.len(), 6);
        assert_eq!(corners.iter().filter(|corner| corner.concave).count(), 1);
        joined(card);
    }
}

#[test]
fn the_step_opens_without_its_corners_overlapping() {
    let mut last = 0.;
    for left in (48..160).rev() {
        let left = left as f32;
        let corners = card(left).corners();
        let (outer, inner) = (corners[4], corners[5]);
        // The convex corner ends before the concave one starts.
        assert!(outer.to.0 <= inner.from.0 + 0.001, "{left}");
        // Both only ever grow as the step deepens.
        let radius = outer.to.0 - left;
        assert!(radius >= last - 0.001, "{left}: {last} then {radius}");
        last = radius;
    }
    assert!((last - 10.5).abs() < 0.01, "{last}");
}

#[test]
fn a_card_too_small_for_its_corners_keeps_them_apart() {
    let tight = SteppedCard {
        right: 170.,
        bottom: 46.,
        ..card(48.)
    };
    joined(tight);
    let corners = tight.corners();
    assert!(corners[0].to.0 <= corners[1].from.0);
    assert!(corners[4].from.1 <= corners[3].to.1 + 0.001);
}

#[test]
fn margins_surround_the_card_and_leave_the_controls_alone() {
    let around = Bounds::new(point(px(48.), px(0.)), size(px(758.), px(600.)));
    let controls = point(px(100.), px(20.));
    let bands = card(48.).margins(around);
    assert_eq!(bands.len(), 3);
    assert!(bands.iter().all(|band| !band.contains(&controls)));
    // Sliding over what stands before `around`, it needs no leading band.
    assert!(
        card(20.)
            .margins(around)
            .iter()
            .all(|band| band.left() >= px(20.))
    );
}
