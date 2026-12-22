pub const MAX_SIDE: u32 = 8_192;
const SIGNATURE: [u8; 8] = *b"\x89PNG\r\n\x1a\n";

#[derive(Debug, PartialEq, Eq)]
pub enum Flaw {
    Broken,
    TooBig,
}

#[cfg(test)]
pub fn check(bytes: &[u8]) -> Result<(), Flaw> {
    dimensions(bytes).map(|_| ())
}

pub fn dimensions(bytes: &[u8]) -> Result<[u32; 2], Flaw> {
    let mut rest = bytes.strip_prefix(&SIGNATURE).ok_or(Flaw::Broken)?;
    let (header, after) = chunk(rest).ok_or(Flaw::Broken)?;
    let size = check_size(header)?;
    rest = after;
    let mut drawn = false;
    loop {
        let (chunk, after) = chunk(rest).ok_or(Flaw::Broken)?;
        match chunk {
            (b"IEND", _) if drawn && after.is_empty() => return Ok(size),
            (b"IEND", _) => return Err(Flaw::Broken),
            (kind, _) => drawn |= kind == b"IDAT",
        }
        rest = after;
    }
}

pub fn header_size(bytes: &[u8]) -> Option<[u32; 2]> {
    let rest = bytes.strip_prefix(&SIGNATURE)?;
    let (header, _) = chunk(rest)?;
    check_size(header).ok()
}

type Chunk<'a> = (&'a [u8; 4], &'a [u8]);

fn chunk(bytes: &[u8]) -> Option<(Chunk<'_>, &[u8])> {
    let (length, rest) = bytes.split_first_chunk::<4>()?;
    let length = u32::from_be_bytes(*length) as usize;
    let (signed, rest) = rest.split_at_checked(length.checked_add(4)?)?;
    let (checksum, rest) = rest.split_first_chunk::<4>()?;
    let (kind, data) = signed.split_first_chunk::<4>()?;
    let intact = crc32fast::hash(signed) == u32::from_be_bytes(*checksum);
    intact.then_some(((kind, data), rest))
}

fn check_size((kind, data): Chunk<'_>) -> Result<[u32; 2], Flaw> {
    let [w0, w1, w2, w3, h0, h1, h2, h3, _, _, _, _, _] = *data else {
        return Err(Flaw::Broken);
    };
    let sides = [[w0, w1, w2, w3], [h0, h1, h2, h3]].map(u32::from_be_bytes);
    if kind != b"IHDR" || sides.contains(&0) {
        Err(Flaw::Broken)
    } else if sides.iter().any(|side| *side > MAX_SIDE) {
        Err(Flaw::TooBig)
    } else {
        Ok(sides)
    }
}

#[cfg(test)]
pub mod samples {
    fn chunk(kind: &[u8; 4], data: &[u8]) -> Vec<u8> {
        let signed = [kind, data].concat();
        let length = (data.len() as u32).to_be_bytes();
        let checksum = crc32fast::hash(&signed).to_be_bytes();
        [&length[..], &signed, &checksum].concat()
    }

    pub fn png(width: u32, height: u32, pixels: &[&[u8]]) -> Vec<u8> {
        let (width, height) = (width.to_be_bytes(), height.to_be_bytes());
        let header = [&width[..], &height, &[8, 6, 0, 0, 0]].concat();
        let pixels = pixels.iter().flat_map(|data| chunk(b"IDAT", data));
        [super::SIGNATURE.to_vec(), chunk(b"IHDR", &header)]
            .concat()
            .into_iter()
            .chain(pixels)
            .chain(chunk(b"IEND", b""))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::samples::png;
    use super::*;

    #[test]
    fn a_whole_png_is_accepted() {
        assert_eq!(check(&png(2880, 1800, &[b"one", b"two"])), Ok(()));
        assert_eq!(check(&png(1, MAX_SIDE, &[b"one"])), Ok(()));
    }

    #[test]
    fn anything_else_is_broken() {
        let good = png(8, 8, &[b"pixels"]);
        let cut = &good[..good.len() - 1];
        let padded = [&good[..], b"<script>"].concat();
        let mut flipped = good.clone();
        flipped[45] ^= 1;
        for bad in [
            b"".as_slice(),
            b"<svg/>",
            b"\xff\xd8\xff\xe0 jpeg",
            &SIGNATURE,
            cut,
            &padded,
            &flipped,
            &png(8, 8, &[]),
            &png(0, 8, &[b"pixels"]),
        ] {
            assert_eq!(check(bad), Err(Flaw::Broken), "{bad:?}");
        }
    }

    #[test]
    fn a_side_no_client_can_draw_is_too_big() {
        assert_eq!(check(&png(8, MAX_SIDE + 1, &[b"one"])), Err(Flaw::TooBig));
    }
}
