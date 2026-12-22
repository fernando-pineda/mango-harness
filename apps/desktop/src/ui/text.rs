use rune::TextStyle;

pub fn sans(size: f32, weight: f32, line_height: f32, tracking_em: f32) -> TextStyle {
    TextStyle::new(size, weight)
        .lh(line_height)
        .tracking(size * tracking_em)
}

pub fn mono(size: f32, weight: f32, line_height: f32, tracking_em: f32) -> TextStyle {
    sans(size, weight, line_height, tracking_em).mono()
}

macro_rules! type_scale {
    ($($name:ident = $size:literal / $line_height:literal, $tracking:literal, $weight:literal;)*) => {
        $(pub fn $name() -> TextStyle {
            TextStyle::new($size, $weight).lh($line_height).tracking($tracking)
        })*
    };
}

type_scale! {
    title_1_medium = 24.0 / 34.0, 0.0, 500.0;
    title_2_medium = 20.0 / 26.0, 0.0, 500.0;
    title_3_medium = 18.0 / 26.0, 0.0, 500.0;
    headline_medium = 16.0 / 22.0, 0.0, 500.0;
    body_regular = 14.0 / 20.0, 0.0, 400.0;
    body_medium = 14.0 / 20.0, 0.0, 500.0;
    body_2_regular = 13.0 / 18.0, 0.0, 400.0;
    body_2_medium = 13.0 / 18.0, 0.0, 500.0;
    caption_1_regular = 12.0 / 16.0, 0.15, 400.0;
    caption_1_medium = 12.0 / 16.0, 0.15, 500.0;
    caption_1_semibold = 12.0 / 16.0, 0.15, 600.0;
}
