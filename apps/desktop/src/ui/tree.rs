use rune::{Color, Curve, Easing, El, LineCap, Shape, canvas_with, col, el};

use crate::theme::Tokens;

pub const UNFOLD: Curve = Curve::tween(0.28, Easing::cubic(0.22, 1.0, 0.36, 1.0));
const BEND: f32 = 6.0;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Guides {
    pub trunks: Vec<f32>,
    pub elbow: Option<Elbow>,
    pub bridge: Option<(f32, f32)>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Elbow {
    pub axis: f32,
    pub reach: f32,
    pub middle: f32,
    pub last: bool,
}

pub fn tree_guides(t: &Tokens, guides: Guides) -> El {
    let ink = t.board.foreground_icon_quaternary;
    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .a11y_hidden()
        .child(
            canvas_with(move |[_, height], _| guides.shape(height, ink)).pin(
                Some(0.0),
                Some(0.0),
                Some(0.0),
                Some(0.0),
            ),
        )
}

pub fn tree_row(row: El) -> El {
    col().py(1.0).child(row)
}

impl Guides {
    fn shape(&self, height: f32, ink: Color) -> Shape {
        let line = |shape: Shape, x: f32, from: f32, to: f32| {
            shape.line([x + 0.5, from], [x + 0.5, to], 1.0, LineCap::Butt, ink)
        };
        let mut shape = self
            .trunks
            .iter()
            .fold(Shape::new(), |shape, x| line(shape, *x, 0.0, height));
        if let Some((x, from)) = self.bridge {
            shape = line(shape, x, from, height);
        }
        let Some(elbow) = self.elbow else {
            return shape;
        };
        let bend = elbow.middle - BEND;
        let end = if elbow.last { bend } else { height };
        line(shape, elbow.axis, 0.0, end).stroke(elbow.curve(bend), 1.0, ink)
    }
}

impl Elbow {
    fn curve(&self, top: f32) -> Vec<[f32; 2]> {
        const STEPS: u8 = 8;
        let x = self.axis + 0.5;
        let mut points: Vec<[f32; 2]> = (0..=STEPS)
            .map(|step| {
                let along = f32::from(step) / f32::from(STEPS);
                [x + BEND * along * along, top + BEND * along * (2.0 - along)]
            })
            .collect();
        points.push([self.axis + self.reach - 0.5, top + BEND]);
        points
    }
}
