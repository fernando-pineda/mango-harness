const START: [u8; 3] = [0, 0, 1];

pub fn units(stream: &[u8]) -> impl Iterator<Item = &[u8]> {
    let starts: Vec<usize> = stream
        .windows(START.len())
        .enumerate()
        .filter(|(_, window)| *window == START)
        .map(|(at, _)| at)
        .collect();
    let ends = starts.iter().skip(1).copied().chain([stream.len()]);
    starts
        .clone()
        .into_iter()
        .zip(ends.collect::<Vec<_>>())
        .map(|(start, end)| {
            let unit = &stream[start + START.len()..end];
            let padding = unit.iter().rev().take_while(|byte| **byte == 0).count();
            &unit[..unit.len() - padding]
        })
        .filter(|unit| !unit.is_empty())
}

pub fn kind(unit: &[u8]) -> u8 {
    unit[0] & 0x1f
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_long_and_short_start_codes() {
        let stream = [
            0, 0, 0, 1, 0x67, 1, 2, 0, 0, 1, 0x68, 3, 0, 0, 0, 1, 0x65, 4,
        ];
        let found: Vec<&[u8]> = units(&stream).collect();
        assert_eq!(found, [&[0x67, 1, 2][..], &[0x68, 3], &[0x65, 4]]);
    }

    #[test]
    fn a_keyframe_carries_its_parameter_sets() {
        let kinds: Vec<u8> = units(include_bytes!("../../fixtures/key.h264"))
            .map(kind)
            .filter(|kind| *kind != 6)
            .collect();
        assert_eq!(kinds, [7, 8, 5]);
    }
}
