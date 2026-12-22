pub const WIDTH: u32 = 1440;
pub const HEIGHT: u32 = 848;
pub const SLOTS: usize = 16;

const STRIDE: u32 = 1600;
const TOP: u32 = 160;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Slot(pub usize);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Bounds {
    pub left: i64,
    pub top: i64,
    pub width: i64,
    pub height: i64,
}

impl Slot {
    pub fn first_free(taken: impl IntoIterator<Item = Self>) -> Option<Self> {
        let taken: Vec<_> = taken.into_iter().collect();
        (0..SLOTS).map(Self).find(|slot| !taken.contains(slot))
    }

    pub fn screen() -> String {
        format!("{}x{}x24", STRIDE * SLOTS as u32, TOP + HEIGHT)
    }

    pub fn region(self) -> String {
        format!("{},{TOP},{WIDTH},{HEIGHT}", self.left())
    }

    pub fn window(self, frame_width: i64, frame_height: i64) -> Bounds {
        Bounds {
            left: i64::from(self.left()),
            top: i64::from(TOP) - frame_height,
            width: i64::from(WIDTH) + frame_width,
            height: i64::from(HEIGHT) + frame_height,
        }
    }

    fn left(self) -> u32 {
        STRIDE * self.0 as u32
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn slots_fit_the_screen_side_by_side_with_even_origins() {
        assert_eq!(Slot::screen(), "25600x1008x24");
        assert_eq!(Slot(0).region(), "0,160,1440,848");
        assert_eq!(Slot(15).region(), "24000,160,1440,848");
    }

    #[test]
    fn the_window_frame_stays_above_the_streamed_region() {
        assert_eq!(
            Slot(2).window(0, 87),
            Bounds {
                left: 3200,
                top: 73,
                width: 1440,
                height: 935
            }
        );
    }

    #[test]
    fn the_lowest_free_slot_is_reused() {
        assert_eq!(Slot::first_free([Slot(0), Slot(2)]), Some(Slot(1)));
        assert_eq!(Slot::first_free((0..SLOTS).map(Slot)), None);
    }
}
