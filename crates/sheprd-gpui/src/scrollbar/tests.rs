#![allow(clippy::unwrap_used)]
use crate::scrollbar::*;
use core::prelude::v1::test;

#[test]
fn the_thumb_widens_and_reverses_from_its_current_width() {
    let width = ScrollbarWidth::default();
    let mut expansion = motion::Toggle::default();
    let start = motion::now();
    expansion.set(true, start, false);
    let mid = start + motion::ENTER / 4;
    let (thickness, opacity) = look(width, expansion.shown(mid), false);
    assert!(thickness > width.rest() && thickness < width.hover());
    assert!(opacity > ALPHA as f32 / 255. && opacity < HOVER_ALPHA as f32 / 255.);

    expansion.set(false, mid, false);
    let (reversed, _) = look(width, expansion.shown(mid), false);
    assert!((reversed - thickness).abs() < 0.001);
    let end = mid + motion::LEAVE;
    assert_eq!(look(width, expansion.shown(end), false).0, width.rest());
    assert!(!expansion.moving(end));
}

#[test]
fn grab_area_always_fits_the_expanded_thumb() {
    for (rest, grab, expected) in [(2, 8, 8.), (6, 8, 13.), (12, 8, 14.), (6, 48, 48.)] {
        let width: ScrollbarWidth = toml::Value::Integer(rest).try_into().unwrap();
        let grab: ScrollbarGrabWidth = toml::Value::Integer(grab).try_into().unwrap();
        assert_eq!(grip_width(width, grab), expected);
        let mut expansion = motion::Toggle::default();
        let now = motion::now();
        for wide in [true, false] {
            expansion.set(wide, now, true);
            assert!(!expansion.moving(now));
            let (thickness, opacity) = look(width, expansion.shown(now), wide);
            assert_eq!(thickness, if wide { width.hover() } else { width.rest() });
            assert_eq!(opacity, if wide { HELD_ALPHA } else { ALPHA } as f32 / 255.);
        }
    }
}

#[test]
fn tiny_tracks_never_claim_a_grip_without_travel() {
    for height in [8., 15., 16., 17.] {
        let view = Bounds::new(point(px(0.), px(0.)), size(px(100.), px(height)));
        let thumb = |offset| scroll_thumb(view, px(offset), px(100.), 6.);
        if height <= 16. {
            assert!(thumb(0.).is_none());
        } else {
            let top = thumb(0.).unwrap();
            let end = thumb(-100.).unwrap();
            assert!(end.top() > top.top());
            assert_eq!(end.bottom(), view.bottom());
        }
    }
}
