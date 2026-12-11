//! Animated Muse-style click ripple overlay painted over a live VM frame.

use gpui::{BorderStyle, Bounds, Hsla, Pixels, Window, fill, outline, point, px, size};
use std::time::Duration;

/// How long an expanding click ripple animates on top of the live frame.
pub(in crate::chat::view) const RIPPLE_DURATION: Duration = Duration::from_millis(1_100);

/// Paints an expanding Muse-style click ripple at the VM pixel coordinate `(x, y)`
/// projected accurately onto the `ObjectFit::Contain` preview bounds.
#[allow(clippy::too_many_arguments)]
pub(in crate::chat::view) fn paint_click_ripple(
    bounds: Bounds<Pixels>,
    screen_size: (u32, u32),
    x: u32,
    y: u32,
    count: u8,
    elapsed: Duration,
    accent: Hsla,
    window: &mut Window,
) {
    let progress = (elapsed.as_secs_f32() / RIPPLE_DURATION.as_secs_f32()).clamp(0., 1.);
    let eased = 1. - (1. - progress).powi(3);
    let sw = screen_size.0 as f32;
    let sh = screen_size.1 as f32;
    if sw <= 0. || sh <= 0. {
        return;
    }
    let scale = (f32::from(bounds.size.width) / sw).min(f32::from(bounds.size.height) / sh);
    let draw_w = sw * scale;
    let draw_h = sh * scale;
    let ox = f32::from(bounds.origin.x) + (f32::from(bounds.size.width) - draw_w) * 0.5;
    let oy = f32::from(bounds.origin.y) + (f32::from(bounds.size.height) - draw_h) * 0.5;
    let cx = ox + (x as f32).clamp(0., sw) * scale;
    let cy = oy + (y as f32).clamp(0., sh) * scale;

    let alpha = (1. - progress).clamp(0., 1.);
    let outer_r = 6. + 22. * eased;
    let ring_bounds = Bounds {
        origin: point(px(cx - outer_r), px(cy - outer_r)),
        size: size(px(outer_r * 2.), px(outer_r * 2.)),
    };
    window.paint_quad(
        outline(
            ring_bounds,
            accent.opacity(alpha * 0.9),
            BorderStyle::default(),
        )
        .corner_radii(px(outer_r))
        .border_widths(px(2.)),
    );

    if count >= 2 {
        let second_r = 4. + 14. * eased;
        let second_bounds = Bounds {
            origin: point(px(cx - second_r), px(cy - second_r)),
            size: size(px(second_r * 2.), px(second_r * 2.)),
        };
        window.paint_quad(
            outline(
                second_bounds,
                accent.opacity(alpha * 0.65),
                BorderStyle::default(),
            )
            .corner_radii(px(second_r))
            .border_widths(px(1.5)),
        );
    }

    let dot_r = 4. * (1. - progress * 0.4);
    let dot_bounds = Bounds {
        origin: point(px(cx - dot_r), px(cy - dot_r)),
        size: size(px(dot_r * 2.), px(dot_r * 2.)),
    };
    window.paint_quad(fill(dot_bounds, accent.opacity(alpha * 0.85)).corner_radii(px(dot_r)));

    if progress < 1. {
        window.request_animation_frame();
    }
}
