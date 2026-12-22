pub const MIN_SCALE: f32 = 0.15;
pub const MAX_SCALE: f32 = 3.0;
const ZOOM_FACTOR: f32 = 1.25;
const FIT_MARGIN_X: f32 = 64.0;
const FIT_MARGIN_TOP: f32 = 56.0;
const FIT_MARGIN_BOTTOM: f32 = 124.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub x: f32,
    pub y: f32,
    pub scale: f32,
}

impl Default for Camera {
    fn default() -> Self {
        Self {
            x: 40.0,
            y: 40.0,
            scale: 1.0,
        }
    }
}

impl Camera {
    pub fn zoom_pct(&self) -> i32 {
        (self.scale * 100.0).round() as i32
    }

    pub fn to_world(self, sx: f32, sy: f32) -> (f32, f32) {
        ((sx - self.x) / self.scale, (sy - self.y) / self.scale)
    }

    pub fn to_screen(self, wx: f32, wy: f32) -> (f32, f32) {
        (wx * self.scale + self.x, wy * self.scale + self.y)
    }

    pub fn pan_by(&mut self, dx: f32, dy: f32) {
        self.x += dx;
        self.y += dy;
    }

    pub fn zoom_around(&mut self, next: f32, pivot_x: f32, pivot_y: f32) {
        let clamped = next.clamp(MIN_SCALE, MAX_SCALE);
        let (wx, wy) = self.to_world(pivot_x, pivot_y);
        self.scale = clamped;
        self.x = pivot_x - wx * clamped;
        self.y = pivot_y - wy * clamped;
    }

    pub fn zoom_step(&mut self, steps: i32, viewport: (f32, f32)) {
        let factor = ZOOM_FACTOR.powi(steps);
        let target = (self.scale * factor * 20.0).round() / 20.0;
        let next = if (target - self.scale).abs() < 0.01 {
            self.scale * factor
        } else {
            target
        };
        self.zoom_around(next, viewport.0 * 0.5, viewport.1 * 0.5);
    }

    pub fn reset_zoom(&mut self, viewport: (f32, f32)) {
        self.zoom_around(1.0, viewport.0 * 0.5, viewport.1 * 0.5);
    }

    pub fn center_on(&mut self, wx: f32, wy: f32, viewport: (f32, f32)) {
        self.x = viewport.0 * 0.5 - wx * self.scale;
        self.y = viewport.1 * 0.5 - wy * self.scale;
    }

    pub fn fit(&mut self, world: (f32, f32), viewport: (f32, f32)) {
        let avail_w = (viewport.0 - FIT_MARGIN_X * 2.0).max(80.0);
        let avail_h = (viewport.1 - FIT_MARGIN_TOP - FIT_MARGIN_BOTTOM).max(80.0);
        let world_w = world.0.max(1.0);
        let world_h = world.1.max(1.0);
        let scale = (avail_w / world_w)
            .min(avail_h / world_h)
            .clamp(MIN_SCALE, 1.0);
        self.scale = scale;
        self.x = (viewport.0 - world_w * scale) * 0.5;
        self.y = FIT_MARGIN_TOP + (avail_h - world_h * scale) * 0.5;
    }

    pub fn focus_rect(&mut self, rect: [f32; 4], viewport: (f32, f32), max_scale: f32) {
        let [rx, ry, rw, rh] = rect;
        let avail_w = (viewport.0 - 160.0).max(120.0);
        let avail_h = (viewport.1 - FIT_MARGIN_TOP - FIT_MARGIN_BOTTOM - 40.0).max(120.0);
        let scale = (avail_w / rw.max(1.0))
            .min(avail_h / rh.max(1.0))
            .clamp(MIN_SCALE, max_scale);
        self.scale = scale;
        let cx = rx + rw * 0.5;
        let cy = ry + rh * 0.5;
        self.x = viewport.0 * 0.5 - cx * scale;
        self.y = FIT_MARGIN_TOP + avail_h * 0.5 - cy * scale;
    }
}
