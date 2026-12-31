//! The two controllers, drawn by hand: only simple shapes where the controls are, and no picture of Valve's.
//!
//! There are two views side by side. The second one is the far side as it is felt with the fingers: left
//! stays left. Seen from behind it would be the other way round, and people would press the wrong one.

use gpui_kit::*;

use crate::model::{Axes, Model, Round};
use crate::record::Progress;

pub const BACK: u32 = 0x14171f;
pub const CARD: u32 = 0x1f2430;
pub const TEXT: u32 = 0xe8eaf0;
pub const DIM: u32 = 0x98a0b3;
pub const ASKED: u32 = 0xffb020;
pub const GOOD: u32 = 0x3ddc84;
pub const WRONG: u32 = 0xff5c5c;
const BODY: u32 = 0x2b3140;
const EDGE: u32 = 0x4a5268;
const IDLE: u32 = 0x3a4255;

/// The size everything here is measured in.
const SCENE: [f32; 2] = [2000.0, 760.0];
/// Where the second view begins.
const FAR: f32 = 1040.0;

/// A box with round corners: the middle, the size, the radius of the corners.
#[derive(Clone, Copy)]
struct Shape(f32, f32, f32, f32, f32);

const fn circle(x: f32, y: f32, radius: f32) -> Shape {
    Shape(x, y, 2.0 * radius, 2.0 * radius, radius)
}

/// One control: the step it belongs to, what is written on it, and where it is.
struct Part(&'static str, &'static str, Shape);

/// Something to go round.
struct Ring(Round, Shape);

struct Look {
    outline: &'static [[f32; 6]],
    from: [f32; 2],
    parts: &'static [Part],
    rings: &'static [Ring],
}

/// Half of the body, from the middle of the top to the middle of the bottom. Each line is a curve: two
/// points that pull it, and its end. The other half is its mirror.
const OLD: Look = Look {
    from: [480.0, 150.0],
    outline: &[
        [640.0, 150.0, 760.0, 160.0, 800.0, 200.0],
        [870.0, 290.0, 915.0, 470.0, 925.0, 620.0],
        [930.0, 730.0, 800.0, 760.0, 745.0, 690.0],
        [700.0, 630.0, 690.0, 575.0, 630.0, 570.0],
        [580.0, 568.0, 530.0, 568.0, 480.0, 568.0],
    ],
    parts: &[
        Part("up", "", Shape(233.0, 248.0, 44.0, 62.0, 12.0)),
        Part("right", "", Shape(301.0, 316.0, 62.0, 44.0, 12.0)),
        Part("down", "", Shape(233.0, 384.0, 44.0, 62.0, 12.0)),
        Part("left", "", Shape(165.0, 316.0, 62.0, 44.0, 12.0)),
        Part("right-pad-click", "", circle(731.0, 316.0, 46.0)),
        Part("l3", "", circle(375.0, 455.0, 40.0)),
        Part("back", "◀", Shape(395.0, 300.0, 62.0, 34.0, 17.0)),
        Part("steam", "S", circle(480.0, 294.0, 38.0)),
        Part("start", "▶", Shape(565.0, 300.0, 62.0, 34.0, 17.0)),
        Part("y", "Y", circle(589.0, 396.0, 27.0)),
        Part("x", "X", circle(533.0, 450.0, 27.0)),
        Part("b", "B", circle(645.0, 450.0, 27.0)),
        Part("a", "A", circle(589.0, 504.0, 27.0)),
        Part("l1", "Left bumper", Shape(FAR + 235.0, 175.0, 270.0, 50.0, 20.0)),
        Part("r1", "Right bumper", Shape(FAR + 725.0, 175.0, 270.0, 50.0, 20.0)),
        Part("l2", "Left trigger", Shape(FAR + 215.0, 270.0, 210.0, 110.0, 34.0)),
        Part("r2", "Right trigger", Shape(FAR + 745.0, 270.0, 210.0, 110.0, 34.0)),
        Part("grip-left", "Left grip", Shape(FAR + 205.0, 470.0, 130.0, 230.0, 46.0)),
        Part("grip-right", "Right grip", Shape(FAR + 755.0, 470.0, 130.0, 230.0, 46.0)),
    ],
    rings: &[
        Ring(Round::LeftPad, circle(233.0, 316.0, 118.0)),
        Ring(Round::RightPad, circle(731.0, 316.0, 118.0)),
        Ring(Round::LeftStick, circle(375.0, 455.0, 74.0)),
    ],
};

const NEW: Look = Look {
    from: [480.0, 130.0],
    outline: &[
        [640.0, 130.0, 760.0, 135.0, 815.0, 185.0],
        [880.0, 290.0, 930.0, 480.0, 938.0, 630.0],
        [940.0, 750.0, 830.0, 755.0, 770.0, 680.0],
        [735.0, 630.0, 700.0, 625.0, 640.0, 625.0],
        [580.0, 625.0, 530.0, 625.0, 480.0, 625.0],
    ],
    parts: &[
        Part("up", "", Shape(200.0, 229.0, 44.0, 56.0, 10.0)),
        Part("right", "", Shape(248.0, 277.0, 56.0, 44.0, 10.0)),
        Part("down", "", Shape(200.0, 325.0, 44.0, 56.0, 10.0)),
        Part("left", "", Shape(152.0, 277.0, 56.0, 44.0, 10.0)),
        Part("view", "", Shape(296.0, 206.0, 60.0, 28.0, 14.0)),
        Part("menu", "", Shape(664.0, 206.0, 60.0, 28.0, 14.0)),
        Part("steam", "S", circle(480.0, 270.0, 32.0)),
        Part("quick", "...", Shape(480.0, 372.0, 60.0, 30.0, 15.0)),
        Part("y", "Y", circle(760.0, 219.0, 28.0)),
        Part("x", "X", circle(702.0, 277.0, 28.0)),
        Part("b", "B", circle(818.0, 277.0, 28.0)),
        Part("a", "A", circle(760.0, 335.0, 28.0)),
        Part("l3", "", circle(348.0, 346.0, 38.0)),
        Part("r3", "", circle(612.0, 346.0, 38.0)),
        Part("left-pad-click", "", circle(312.0, 520.0, 38.0)),
        Part("right-pad-click", "", circle(648.0, 520.0, 38.0)),
        Part("grip-left", "", Shape(108.0, 560.0, 60.0, 190.0, 30.0)),
        Part("grip-right", "", Shape(852.0, 560.0, 60.0, 190.0, 30.0)),
        Part("l1", "L1", Shape(FAR + 235.0, 165.0, 270.0, 50.0, 20.0)),
        Part("r1", "R1", Shape(FAR + 725.0, 165.0, 270.0, 50.0, 20.0)),
        Part("l2", "L2", Shape(FAR + 215.0, 260.0, 210.0, 110.0, 34.0)),
        Part("r2", "R2", Shape(FAR + 745.0, 260.0, 210.0, 110.0, 34.0)),
        Part("l4", "L4", Shape(FAR + 230.0, 410.0, 90.0, 100.0, 40.0)),
        Part("l5", "L5", Shape(FAR + 205.0, 540.0, 90.0, 100.0, 40.0)),
        Part("r4", "R4", Shape(FAR + 730.0, 410.0, 90.0, 100.0, 40.0)),
        Part("r5", "R5", Shape(FAR + 755.0, 540.0, 90.0, 100.0, 40.0)),
    ],
    rings: &[
        Ring(Round::LeftStick, circle(348.0, 346.0, 70.0)),
        Ring(Round::RightStick, circle(612.0, 346.0, 70.0)),
        Ring(Round::LeftPad, Shape(312.0, 520.0, 184.0, 184.0, 34.0)),
        Ring(Round::RightPad, Shape(648.0, 520.0, 184.0, 184.0, 34.0)),
    ],
};

fn look(model: Model) -> &'static Look {
    match model {
        Model::Y2015 => &OLD,
        Model::Y2026 => &NEW,
    }
}

/// The controller. `progress` is None on the first screen, where nothing is asked for yet.
/// `beat` goes from 0 to 1 and back: what is asked for breathes with it.
pub fn controller(model: Model, progress: Option<Progress>, beat: f32) -> impl IntoElement {
    canvas(|_, _, _| (), move |bounds, (), window, cx| paint(model, progress.as_ref(), beat, bounds, window, cx))
        .size_full()
}

struct Pen<'a> {
    at: Point<Pixels>,
    scale: f32,
    window: &'a mut Window,
    cx: &'a mut App,
}

impl Pen<'_> {
    fn point(&self, x: f32, y: f32) -> Point<Pixels> {
        self.at + point(px(x * self.scale), px(y * self.scale))
    }

    fn shape(&mut self, shape: Shape, fill: Hsla, edge: Hsla, width: f32) {
        let Shape(x, y, w, h, radius) = shape;
        let bounds =
            Bounds { origin: self.point(x - w / 2.0, y - h / 2.0), size: size(px(w * self.scale), px(h * self.scale)) };
        let (radius, width) = (px(radius * self.scale), px((width * self.scale).max(1.0)));
        self.window.paint_quad(quad(bounds, radius, fill, width, edge, BorderStyle::Solid));
    }

    fn text(&mut self, text: &str, x: f32, y: f32, height: f32, color: Hsla) {
        if text.is_empty() {
            return;
        }
        let run = TextRun { len: text.len(), font: self.window.text_style().font(), color, ..Default::default() };
        let height = px(height * self.scale);
        let line = self.window.text_system().shape_line(text.to_owned().into(), height, &[run], None);
        let at = self.point(x, y) - point(line.width() / 2.0, height * 0.65);
        let _ = line.paint(at, height * 1.3, TextAlign::Left, None, self.window, self.cx);
    }

    /// The body, or its half mirrored to the other side.
    fn body(&mut self, look: &Look, shift: f32) {
        let mirror = |x: f32| 960.0 - x;
        for stroke in [false, true] {
            let mut path = if stroke { PathBuilder::stroke(px(4.0 * self.scale)) } else { PathBuilder::fill() };
            path.move_to(self.point(shift + look.from[0], look.from[1]));
            for &[ax, ay, bx, by, x, y] in look.outline {
                path.cubic_bezier_to(self.point(shift + x, y), self.point(shift + ax, ay), self.point(shift + bx, by));
            }
            // Back up the other side: the same curves from their ends to their beginnings.
            for (index, &[ax, ay, bx, by, _, _]) in look.outline.iter().enumerate().rev() {
                let [x, y] =
                    if index == 0 { look.from } else { [look.outline[index - 1][4], look.outline[index - 1][5]] };
                path.cubic_bezier_to(
                    self.point(shift + mirror(x), y),
                    self.point(shift + mirror(bx), by),
                    self.point(shift + mirror(ax), ay),
                );
            }
            path.close();
            if let Ok(path) = path.build() {
                self.window.paint_path(path, rgb(if stroke { EDGE } else { BODY }));
            }
        }
    }
}

fn color(hex: u32, alpha: f32) -> Hsla {
    Hsla::from(rgb(hex)).opacity(alpha)
}

fn paint(
    model: Model,
    progress: Option<&Progress>,
    beat: f32,
    bounds: Bounds<Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    let (width, height) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
    // The first screen has room for the front only.
    let wide = if progress.is_some() { SCENE[0] } else { 960.0 };
    let scale = (width / wide).min(height / SCENE[1]);
    let gap = point(px((width - wide * scale) / 2.0), px((height - SCENE[1] * scale) / 2.0));
    let mut pen = Pen { at: bounds.origin + gap, scale, window, cx };
    let look = look(model);
    let steps = model.steps();
    let step = progress.map(|progress| &steps[progress.step]);
    let (buttons, axes) = progress.map_or((0, Axes::default()), |progress| (progress.buttons, progress.axes));

    pen.body(look, 0.0);
    if progress.is_some() {
        pen.body(look, FAR);
        pen.text("FRONT", 480.0, 60.0, 30.0, color(DIM, 1.0));
        pen.text("FAR SIDE, under your fingers: left is left", FAR + 480.0, 60.0, 30.0, color(DIM, 1.0));
        pen.text("L", FAR + 60.0, 110.0, 44.0, color(DIM, 1.0));
        pen.text("R", FAR + 900.0, 110.0, 44.0, color(DIM, 1.0));
    }

    for &Ring(round, shape) in look.rings {
        let place = step.and_then(|step| step.round.iter().position(|&one| one == round));
        let asked = place.is_some();
        // The pad that shares its bits with a stick is asked for by a bit and not by going round.
        let held = step.is_some_and(|step| step.hold.is_some() && matches!(round, Round::LeftStick | Round::LeftPad));
        let (edge, width) = if asked || held { (color(ASKED, 0.5 + 0.5 * beat), 8.0) } else { (color(EDGE, 1.0), 4.0) };
        pen.shape(shape, color(BACK, 0.55), edge, width);
        let Shape(x, y, w, ..) = shape;
        if let (Some(place), Some(progress)) = (place, progress) {
            let seen = progress.round.get(place).copied().unwrap_or(0);
            for direction in 0..8 {
                let (sin, cos) = (direction as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
                let done = seen >> direction & 1 == 1;
                let fill = if done { color(GOOD, 1.0) } else { color(ASKED, 0.25 + 0.35 * beat) };
                pen.shape(circle(x + cos * w * 0.62, y - sin * w * 0.62, 11.0), fill, fill, 1.0);
            }
        }
    }

    // The first screen shows the front only.
    let shown = look.parts.iter().filter(|part| progress.is_some() || part.2.0 < FAR);
    for Part(id, label, shape) in shown {
        let bit = steps.iter().find(|step| step.id == *id).and_then(|step| step.bit).unwrap_or(0);
        let asked = step.is_some_and(|step| step.bit == Some(bit) && step.press.is_some());
        let down = buttons & bit != 0;
        let passed = progress.is_some_and(|progress| progress.passed);
        let (fill, edge) = match (asked, down || passed) {
            (true, true) => (color(GOOD, 1.0), color(GOOD, 1.0)),
            (true, false) => (color(ASKED, 0.35 + 0.65 * beat), color(ASKED, 1.0)),
            // The handles are held all the time, so touching them is nothing wrong.
            (false, _) if !down => (color(IDLE, 1.0), color(EDGE, 1.0)),
            (false, _) if model.touches() & bit != 0 => (color(GOOD, 0.35), color(GOOD, 0.6)),
            (false, _) if step.is_some_and(|step| step.press.is_some()) => (color(WRONG, 1.0), color(WRONG, 1.0)),
            (false, _) => (color(GOOD, 0.7), color(GOOD, 1.0)),
        };
        pen.shape(*shape, fill, edge, 3.0);
        let Shape(x, y, w, h, _) = *shape;
        for (index, trigger) in ["l2", "r2"].into_iter().enumerate() {
            if *id == trigger && axes.triggers[index] > 0.0 {
                let long = (w - 40.0) * axes.triggers[index].min(1.0);
                let left = x - (w - 40.0) / 2.0 + long / 2.0;
                pen.shape(Shape(left, y + h / 2.0 - 16.0, long, 12.0, 6.0), color(TEXT, 0.9), color(TEXT, 0.0), 1.0);
            }
        }
        let ink = if asked && (down || beat > 0.3) { color(BACK, 1.0) } else { color(TEXT, 1.0) };
        pen.text(label, x, y, if label.len() > 3 { 28.0 } else { 32.0 }, ink);
    }

    for &Ring(round, Shape(x, y, w, ..)) in look.rings {
        let [right, up] = axes.of(round);
        if right.hypot(up) > 0.05 {
            pen.shape(circle(x + right * w * 0.42, y - up * w * 0.42, 15.0), color(TEXT, 0.95), color(BACK, 1.0), 3.0);
        }
    }
}

#[cfg(test)]
mod tests {
    // Not everything: GPUI has a `test` of its own.
    use super::look;
    use crate::model::Model;

    /// A step that is not on the drawing would ask for something nobody can see.
    #[test]
    fn everything_that_is_asked_for_is_on_the_drawing() {
        for model in [Model::Y2015, Model::Y2026] {
            let steps = model.steps();
            for step in &steps {
                let bit = |id: &str| steps.iter().find(|step| step.id == id).and_then(|step| step.bit);
                let button = step.press.is_none() || look(model).parts.iter().any(|part| bit(part.0) == step.bit);
                let rings = step.round.iter().all(|round| look(model).rings.iter().any(|ring| ring.0 == *round));
                assert!(button && rings, "{} {}", model.name(), step.id);
            }
            for part in look(model).parts {
                assert!(steps.iter().any(|step| step.id == part.0), "{} {}", model.name(), part.0);
            }
        }
    }
}
