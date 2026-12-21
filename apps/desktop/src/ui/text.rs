use rune::TextStyle;

pub fn sans(size: f32, weight: f32, line_height: f32, tracking_em: f32) -> TextStyle {
    TextStyle::new(size, weight)
        .lh(line_height)
        .tracking(size * tracking_em)
}

pub fn mono(size: f32, weight: f32, line_height: f32, tracking_em: f32) -> TextStyle {
    sans(size, weight, line_height, tracking_em).mono()
}
