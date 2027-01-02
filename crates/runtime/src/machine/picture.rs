//! What has changed on a screen.
//!
//! A complete picture takes long over the internet, and most of it is as before. So a
//! picture is divided into tiles. Whoever looks at it says which ones they have, and
//! gets the others.

use std::collections::hash_map::DefaultHasher;
use std::hash::Hasher;
use std::io::Write;
use std::ops::Range;

use flate2::Compression;
use flate2::write::ZlibEncoder;
use qf_crypto::bytes;
use qf_types::{ErrorCode, Failure, OrFail};
use serde::Serialize;

/// Width and height of a tile.
const TILE: usize = 64;
/// Bytes of a pixel: red, green and blue.
const PIXEL: usize = 3;
/// More bytes of pixels wait for the next answer.
const MOST: usize = 1536 * 1024;
/// Length of the checksum of a tile.
const SUM: usize = 8;

/// A picture as QEMU writes it, in the format PPM.
pub(super) struct Picture<'a> {
    width: usize,
    height: usize,
    pixels: &'a [u8],
}

/// What somebody has to draw to be up to date.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Changes {
    /// Size of the whole screen.
    pub width: usize,
    /// Size of the whole screen.
    pub height: usize,
    /// What they have afterwards. They say so the next time.
    pub seen: String,
    /// The places that have changed: left, top, width and height.
    pub parts: Vec<[usize; 4]>,
    /// Their pixels one after the other, compressed, in Base64. Each line begins with a
    /// pixel, what follows are differences to the pixel before.
    pub data: String,
}

impl<'a> Picture<'a> {
    /// Reads it. Without an answer, it is not complete.
    pub(super) fn read(data: &'a [u8]) -> Option<Self> {
        let mut parts = data.splitn(4, |&byte| byte == b'\n');
        let (kind, size, depth) = (parts.next()?, parts.next()?, parts.next()?);
        let pixels = parts.next()?;
        let (width, height) = std::str::from_utf8(size).ok()?.split_once(' ')?;
        let (width, height): (usize, usize) = (width.parse().ok()?, height.parse().ok()?);
        let whole = width.checked_mul(height)?.checked_mul(PIXEL)?;
        let is_complete = whole > 0 && pixels.len() == whole;
        (kind == b"P6" && depth == b"255" && is_complete).then_some(Self {
            width,
            height,
            pixels,
        })
    }

    /// What is new for somebody who has seen this much.
    pub(super) fn changes(&self, seen: &str) -> Result<Changes, Failure> {
        let size = [self.width, self.height].map(|one| (one as u32).to_le_bytes());
        let size = size.concat();
        let seen = bytes::read(seen).unwrap_or_default();
        // Another size means another picture.
        let known = seen.strip_prefix(size.as_slice()).unwrap_or_default();
        let mut known = known.as_chunks::<SUM>().0.iter();
        let mut now = size;
        let mut parts: Vec<[usize; 4]> = Vec::new();
        let mut length = 0;
        for [left, top, width, height] in self.tiles() {
            let sum = self.sum([left, top, width, height]);
            let before = known.next();
            if before == Some(&sum) || length > MOST {
                now.extend_from_slice(before.unwrap_or(&[0; SUM]));
                continue;
            }
            now.extend_from_slice(&sum);
            length += width * height * PIXEL;
            match parts.last_mut() {
                Some(last) if last[1] == top && last[0] + last[2] == left => last[2] += width,
                _ => parts.push([left, top, width, height]),
            }
        }
        Ok(Changes {
            width: self.width,
            height: self.height,
            seen: bytes::text(&now),
            data: self.pack(&parts)?,
            parts,
        })
    }

    fn tiles(&self) -> impl Iterator<Item = [usize; 4]> + use<> {
        let (width, height) = (self.width, self.height);
        (0..height).step_by(TILE).flat_map(move |top| {
            let high = TILE.min(height - top);
            (0..width)
                .step_by(TILE)
                .map(move |left| [left, top, TILE.min(width - left), high])
        })
    }

    /// The lines of a part of it.
    fn lines(&self, [left, top, width, height]: [usize; 4]) -> impl Iterator<Item = &[u8]> {
        (top..top + height).filter_map(move |line| {
            let start = (line * self.width + left) * PIXEL;
            let place: Range<usize> = start..start + width * PIXEL;
            self.pixels.get(place)
        })
    }

    fn sum(&self, tile: [usize; 4]) -> [u8; SUM] {
        let mut sum = DefaultHasher::new();
        for line in self.lines(tile) {
            sum.write(line);
        }
        sum.finish().to_le_bytes()
    }

    fn pack(&self, parts: &[[usize; 4]]) -> Result<String, Failure> {
        let mut pack = ZlibEncoder::new(Vec::new(), Compression::fast());
        let mut changed = Vec::new();
        let packed = parts
            .iter()
            .flat_map(|&part| self.lines(part))
            .try_for_each(|line| {
                let before = std::iter::repeat_n(&0, PIXEL).chain(line);
                changed.clear();
                changed.extend(line.iter().zip(before).map(|(a, b)| a.wrapping_sub(*b)));
                pack.write_all(&changed)
            })
            .and_then(|()| pack.finish());
        Ok(bytes::text(&packed.or_fail(
            ErrorCode::Unavailable,
            "the picture of the screen",
        )?))
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use flate2::read::ZlibDecoder;

    use super::*;

    fn made(width: usize, height: usize, pixels: &[u8]) -> Vec<u8> {
        [format!("P6\n{width} {height}\n255\n").as_bytes(), pixels].concat()
    }

    #[test]
    fn only_what_has_changed_is_sent() {
        let (width, height) = (200, 100);
        let mut pixels = vec![7; width * height * PIXEL];
        let data = made(width, height, &pixels);
        let first = Picture::read(&data).unwrap().changes("").unwrap();
        assert_eq!(first.parts, [[0, 0, 200, 64], [0, 64, 200, 36]]);
        let again = Picture::read(&data).unwrap().changes(&first.seen).unwrap();
        assert!(again.parts.is_empty());
        assert_eq!(again.seen, first.seen);

        // The last pixel, in a tile that is smaller than the others.
        let last = pixels.len() - 1;
        pixels[last] = 9;
        let data = made(width, height, &pixels);
        let changes = Picture::read(&data).unwrap().changes(&first.seen).unwrap();
        assert_eq!(changes.parts, [[192, 64, 8, 36]]);
        let packed = bytes::read(&changes.data).unwrap();
        let mut lines = Vec::new();
        ZlibDecoder::new(&packed[..])
            .read_to_end(&mut lines)
            .unwrap();
        assert_eq!(lines.len(), 8 * 36 * PIXEL);
        assert_eq!(lines[..6], [7, 7, 7, 0, 0, 0]);
        assert_eq!(lines[lines.len() - 3..], [0, 0, 2]);
        // Nonsense counts as nothing seen.
        let all = Picture::read(&data).unwrap().changes("?").unwrap();
        assert_eq!(all.parts.len(), 2);
    }

    #[test]
    fn a_large_picture_comes_in_several_answers() {
        let data = made(1024, 768, &vec![1; 1024 * 768 * PIXEL]);
        let picture = Picture::read(&data).unwrap();
        let (mut seen, mut pixels, mut answers) = (String::new(), 0, 0);
        loop {
            let changes = picture.changes(&seen).unwrap();
            if changes.parts.is_empty() {
                break;
            }
            pixels += changes
                .parts
                .iter()
                .map(|part| part[2] * part[3])
                .sum::<usize>();
            answers += 1;
            seen = changes.seen;
        }
        assert_eq!((pixels, answers), (1024 * 768, 2));
    }

    #[test]
    fn a_damaged_picture_is_noticed() {
        let whole = made(2, 1, &[0; 6]);
        assert!(Picture::read(&whole).is_some());
        for wrong in [
            &whole[..whole.len() - 1],
            b"P5\n2 1\n255\n000000",
            b"P6\n99999999999999 99999999999999\n255\n",
            b"P6\n0 0\n255\n",
            b"",
        ] {
            assert!(Picture::read(wrong).is_none());
        }
    }
}
