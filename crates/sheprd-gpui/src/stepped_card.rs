//! A card whose leading edge steps around controls that stand in its top
//! corner. Its lower part reaches further than its upper part, which stops
//! where the controls end; one convex and one concave corner join the two.
//! As the lower edge slides toward the controls' end the step closes, until
//! a plain rounded card is left.
//!
//! The shape is plain numbers, and knows nothing of what the card holds or
//! which window draws it: anything that has a leading edge to slide, a step
//! to keep clear, and a [`Colors`] can paint one.

use gpui::{Bounds, Hsla, Path, PathBuilder, Pixels, Window, fill, point, px};

/// The handle length that makes a cubic curve a quarter circle.
const QUARTER: f32 = 0.552_284_8;

/// A step shallower than this is not drawn.
const SHALLOW: f32 = 0.3;

/// The lower corner's radius when the step only just opens.
const OPENING_RADIUS: f32 = 2.;

/// Width of the line around the card.
const LINE: f32 = 1.;

/// The room kept clear in the card's top leading corner.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Step {
    /// Where the controls end, and the card's upper part begins.
    pub(crate) right: f32,
    /// Where the controls' row ends, and the card's lower part begins.
    pub(crate) bottom: f32,
    /// How far the lower part reaches past the upper once at rest. The
    /// corners grow to their full radius as it comes this far.
    pub(crate) reach: f32,
}

/// The card, in the coordinates of whatever paints it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct SteppedCard {
    /// The lower part's leading edge, the one that slides.
    pub(crate) left: f32,
    pub(crate) top: f32,
    pub(crate) right: f32,
    pub(crate) bottom: f32,
    pub(crate) radius: f32,
    pub(crate) step: Option<Step>,
}

/// What a card is painted with.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Colors {
    /// Around the card.
    pub(crate) chrome: Hsla,
    /// The card's own ground.
    pub(crate) ground: Hsla,
    /// The hairline along its edge.
    pub(crate) line: Hsla,
}

type Spot = (f32, f32);

/// One rounded corner of the outline: an arc from `from` to `to` that bends
/// toward `corner`, where the two edges would have met.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Corner {
    from: Spot,
    corner: Spot,
    to: Spot,
    /// The card lies on the corner's side of the arc, rather than the
    /// chrome: the inner corner of the step.
    concave: bool,
}

impl Corner {
    /// The arc's two handles.
    fn handles(&self) -> (Spot, Spot) {
        let toward = |from: Spot| {
            (
                from.0 + (self.corner.0 - from.0) * QUARTER,
                from.1 + (self.corner.1 - from.1) * QUARTER,
            )
        };
        (toward(self.from), toward(self.to))
    }

    /// What the arc cuts off its corner.
    fn wedge(&self) -> Option<Path> {
        let (a, b) = self.handles();
        let mut path = PathBuilder::fill();
        path.move_to(at(self.corner));
        path.line_to(at(self.from));
        path.cubic_bezier_to(at(self.to), at(a), at(b));
        path.close();
        path.build().ok()
    }
}

fn at((x, y): Spot) -> gpui::Point<Pixels> {
    point(px(x), px(y))
}

impl SteppedCard {
    /// Where the card's upper part begins.
    pub(crate) fn upper_left(&self) -> f32 {
        self.open_step()
            .map_or(self.left, |step| step.right.max(self.left))
    }

    /// The step, while it is deep enough to see.
    fn open_step(&self) -> Option<Step> {
        self.step
            .filter(|step| step.right - self.left >= SHALLOW && step.bottom > self.top)
    }

    /// The outline's corners, clockwise from the top leading one.
    fn corners(&self) -> Vec<Corner> {
        let (top, right, bottom, left) = (self.top, self.right, self.bottom, self.left);
        let upper = self.upper_left();
        let r = self
            .radius
            .min((right - upper) / 2.)
            .min((bottom - top) / 2.)
            .max(0.);
        let turn = |from, corner, to| Corner {
            from,
            corner,
            to,
            concave: false,
        };
        let step = self.open_step();
        // The upper part is only as tall as the step.
        let crown = step.map_or(r, |step| r.min((step.bottom - top) / 2.));
        let mut corners = vec![
            turn((upper, top + crown), (upper, top), (upper + crown, top)),
            turn((right - r, top), (right, top), (right, top + r)),
            turn((right, bottom - r), (right, bottom), (right - r, bottom)),
            turn((left + r, bottom), (left, bottom), (left, bottom - r)),
        ];
        if let Some(step) = step {
            let depth = step.right - left;
            // Both corners share the step's depth: the outer one opens up
            // with it, and the inner one takes what is left.
            let come = (depth / step.reach.max(1.)).clamp(0., 1.);
            let opened = OPENING_RADIUS + (self.radius - OPENING_RADIUS) * come.powf(1.4);
            let outer = (depth * 0.45)
                .min(opened)
                .min((bottom - r - step.bottom).max(0.));
            let inner = (depth - outer).min(crown);
            let y = step.bottom;
            corners.push(turn((left, y + outer), (left, y), (left + outer, y)));
            corners.push(Corner {
                from: (upper - inner, y),
                corner: (upper, y),
                to: (upper, y - inner),
                concave: true,
            });
        }
        corners
    }

    /// Use exactly the same outline for the fill, its complement and the hairline.
    fn outline(&self, mut path: PathBuilder) -> Option<Path> {
        let corners = self.corners();
        let first = corners.first()?;
        path.move_to(at(first.from));
        for corner in &corners {
            let (a, b) = corner.handles();
            path.line_to(at(corner.from));
            path.cubic_bezier_to(at(corner.to), at(a), at(b));
        }
        path.close();
        path.build().ok()
    }

    /// GPUI fills paths even-odd, so the card cuts a hole out of the chrome.
    /// Include the part of the sidebar the card has already crossed.
    fn surroundings(&self, around: Bounds<Pixels>) -> Option<Path> {
        let left = around.left().min(px(self.left));
        let mut path = PathBuilder::fill();
        path.move_to(point(left, around.top()));
        path.line_to(point(left, around.bottom()));
        path.line_to(around.bottom_right());
        path.line_to(around.top_right());
        path.close();
        self.outline(path)
    }

    /// A translucent card owns both backgrounds. Paint them before the
    /// content, leaving any native pages below the window uncovered.
    pub(crate) fn paint_background(
        &self,
        around: Bounds<Pixels>,
        colors: Colors,
        pages_under: &impl Fn(Bounds<Pixels>) -> Option<Vec<Bounds<Pixels>>>,
        window: &mut Window,
    ) {
        if let Some(chrome) = self.surroundings(around) {
            window.paint_path(chrome, colors.chrome);
        }
        let Some(ground) = self.outline(PathBuilder::fill()) else {
            return;
        };
        let bounds = Bounds::from_corners(at((self.left, self.top)), at((self.right, self.bottom)));
        match pages_under(bounds) {
            None => window.paint_path(ground, colors.ground),
            Some(pieces) => {
                for bounds in pieces {
                    window.with_content_mask(Some(gpui::ContentMask { bounds }), |window| {
                        window.paint_path(ground.clone(), colors.ground);
                    });
                }
            }
        }
    }

    /// The straight bands of `around` outside the card. The step's own room
    /// is left to whoever draws the controls in it.
    fn margins(&self, around: Bounds<Pixels>) -> Vec<Bounds<Pixels>> {
        let band = |left: Pixels, top: Pixels, right: Pixels, bottom: Pixels| {
            Bounds::from_corners(point(left, top), point(right, bottom))
        };
        let (left, top) = (px(self.left), px(self.top));
        let (right, bottom) = (px(self.right), px(self.bottom));
        let edge = around.left().min(left);
        [
            band(edge, around.top(), left, around.bottom()),
            band(right, around.top(), around.right(), around.bottom()),
            band(px(self.upper_left()), around.top(), right, top),
            band(left, bottom, right, around.bottom()),
        ]
        .into_iter()
        .filter(|band| band.size.width > px(0.) && band.size.height > px(0.))
        .collect()
    }

    /// Paints the chrome over whatever of `around` lies outside the card,
    /// then its edge. Call it after the card's content has painted, so its
    /// corners trim what the card holds.
    pub(crate) fn paint(&self, around: Bounds<Pixels>, colors: Colors, window: &mut Window) {
        if colors.chrome.a == 1. {
            self.trim(around, colors, window);
        }
        if let Some(line) = self.outline(PathBuilder::stroke(px(LINE))) {
            window.paint_path(line, colors.line);
        }
    }

    fn trim(&self, around: Bounds<Pixels>, colors: Colors, window: &mut Window) {
        for band in self.margins(around) {
            window.paint_quad(fill(band, colors.chrome));
        }
        for corner in self.corners() {
            if let Some(wedge) = corner.wedge() {
                let color = if corner.concave {
                    colors.ground
                } else {
                    colors.chrome
                };
                window.paint_path(wedge, color);
            }
        }
    }
}

#[cfg(test)]
mod tests;
