#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Frame {
    pub width: u32,
    pub height: u32,
    pub y: Vec<u8>,
    pub uv: Vec<u8>,
}

impl Frame {
    pub fn rgb(&self, x: u32, y: u32) -> [u8; 3] {
        let (w, x, y) = (self.width as usize, x as usize, y as usize);
        let luma = 298 * (i32::from(self.y[y * w + x]) - 16);
        let chroma = y / 2 * w + x / 2 * 2;
        let u = i32::from(self.uv[chroma]) - 128;
        let v = i32::from(self.uv[chroma + 1]) - 128;
        [luma + 409 * v, luma - 100 * u - 208 * v, luma + 516 * u]
            .map(|c| ((c + 128) >> 8).clamp(0, 255) as u8)
    }

    pub fn to_rgb(&self) -> Vec<u8> {
        (0..self.height)
            .flat_map(|y| (0..self.width).map(move |x| (x, y)))
            .flat_map(|(x, y)| self.rgb(x, y))
            .collect()
    }
}
