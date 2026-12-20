//! The finished picture inside a Photoshop file.
//!
//! Photoshop ends its files with one flat copy of the document, drawn by itself. Reading that
//! gives exactly what its window showed, and nothing here has to understand layers or effects.

use crate::art::to_srgb;
use image::RgbaImage;
use moxcms::Layout;

/// What is left of the file, or of a part of it. Photoshop writes the big end of a number first.
struct Bytes<'a>(&'a [u8]);

impl<'a> Bytes<'a> {
    fn take(&mut self, n: usize) -> Option<&'a [u8]> {
        let (a, b) = self.0.split_at_checked(n)?;
        self.0 = b;
        Some(a)
    }

    fn number(&mut self, bytes: usize) -> Option<usize> {
        Some(self.take(bytes)?.iter().fold(0, |n, b| n << 8 | usize::from(*b)))
    }

    /// A part that starts with its own length.
    fn part(&mut self, bytes: usize) -> Option<Self> {
        let n = self.number(bytes)?;
        self.take(n).map(Bytes)
    }
}

/// Undo PackBits: a count, then that many bytes as they are, or one byte to repeat.
fn unpack(mut from: Bytes, to: &mut [u8]) -> Option<()> {
    let mut at = 0;
    while at < to.len() {
        let n = from.number(1)?;
        let run = if n < 128 { n + 1 } else { 257 - n };
        if n == 128 {
            continue;
        }
        let to = to.get_mut(at..at + run)?;
        if n < 128 {
            to.copy_from_slice(from.take(run)?)
        } else {
            to.fill(from.number(1)? as u8)
        }
        at += run;
    }
    Some(())
}

/// Whether the first channel after the colours says how see-through the picture is.
fn has_clear(mut layers: Bytes, wide: usize) -> Option<bool> {
    let below = |b: &[u8]| b.first().is_some_and(|b| b & 0x80 != 0); // a layer count under zero says so
    let info = layers.part(wide)?;
    if !info.0.is_empty() {
        return Some(below(info.0));
    }
    // With 16 bits a channel the layers are listed further down.
    layers.part(4)?;
    while let Some(_mark) = layers.take(4) {
        let key = layers.take(4)?;
        let long = matches!(
            key,
            b"LMsk"
                | b"Lr16"
                | b"Lr32"
                | b"Layr"
                | b"Mt16"
                | b"Mt32"
                | b"Mtrn"
                | b"Alph"
                | b"FMsk"
                | b"lnk2"
                | b"FEid"
                | b"FXid"
                | b"PxSD"
        );
        let n = layers.number(if long { wide } else { 4 })?;
        let body = layers.take(n)?;
        if key == b"Lr16" {
            return Some(below(body));
        }
        layers.take(n.next_multiple_of(4) - n);
    }
    Some(false)
}

pub fn read(data: &[u8]) -> Result<RgbaImage, String> {
    let cut = || "the file is damaged or not all there".to_string();
    let mut b = Bytes(data);
    let mut head = Bytes(b.take(26).ok_or_else(cut)?);
    let (mark, version) = (head.take(4), head.number(2));
    head.take(6);
    let [channels, h, w, depth, mode] = [2, 4, 4, 2, 2].map(|n| head.number(n).unwrap_or_default());
    if mark != Some(b"8BPS") || !matches!(version, Some(1 | 2)) {
        return Err("not a Photoshop file".into());
    }
    let wide = if version == Some(2) { 8 } else { 4 };
    let colours = match mode {
        1 | 8 => 1,
        3 => 3,
        4 => 4,
        _ => 0,
    };
    if colours == 0 || !matches!(depth, 8 | 16) {
        return Err("only RGB, CMYK and grey files with 8 or 16 bits a channel can be read. In Photoshop, choose Image, Mode, RGB Color".into());
    }
    // As much as the largest file printers accept, so that a damaged size cannot ask for all the memory.
    if w * h == 0 || w.max(h) > 300_000 || w * h > 20_000 * 20_000 || channels < colours {
        return Err(cut());
    }
    let parts = || Some((b.part(4)?, b.part(4)?, b.part(wide)?, b));
    let (_palette, mut notes, layers, mut b) = parts().ok_or_else(cut)?;

    let mut profile = None;
    while let Some(_mark) = notes.take(4) {
        let mut note = || {
            let id = notes.number(2)?;
            let name = notes.number(1)?;
            notes.take(name | 1)?; // with its length, an even number of bytes
            let body = notes.part(4)?.0;
            notes.take(body.len() % 2);
            Some((id, body))
        };
        match note().ok_or_else(cut)? {
            (1039, body) => profile = Some(body),
            (1057, [_, _, _, _, 0, ..]) => {
                return Err("saved without a picture of the whole. In Photoshop's settings, under File Handling, set \
                            Maximize PSD and PSB File Compatibility to Always, then save it again"
                    .into());
            }
            _ => {}
        }
    }
    let clear = channels > colours && has_clear(layers, wide).ok_or_else(cut)?;

    let step = depth / 8; // of two bytes, the first is the one that counts
    let mut read = || {
        let packed = match b.number(2)? {
            0 => false,
            1 => true,
            _ => return None,
        };
        let count = wide / 2;
        let mut sizes = Bytes(if packed { b.take(h * channels * count)? } else { &[] });
        let mut line = vec![0; w * step];
        let mut planes = vec![];
        for _ in 0..colours + usize::from(clear) {
            let mut plane = Vec::with_capacity(w * h);
            for _ in 0..h {
                if packed {
                    let n = sizes.number(count)?;
                    unpack(Bytes(b.take(n)?), &mut line)?;
                } else {
                    line.copy_from_slice(b.take(w * step)?);
                }
                plane.extend(line.iter().step_by(step));
            }
            planes.push(plane);
        }
        Some(planes)
    };
    let planes = read().ok_or_else(cut)?;

    let alpha = |i: usize| if clear { planes[colours][i] } else { 255 };
    let mut ink = Vec::with_capacity(w * h * colours);
    for i in 0..w * h {
        let a = u32::from(alpha(i)).max(1);
        for plane in &planes[..colours] {
            // Photoshop lays the flat copy on white, which would leave a pale edge on a dark shirt.
            let v = 255 - ((255 - u32::from(plane[i])) * 255 / a).min(255);
            ink.push(if colours == 4 { 255 - v as u8 } else { v as u8 });
        }
    }
    let layout = match colours {
        1 => Layout::Gray,
        3 => Layout::Rgb,
        _ => Layout::Rgba, // how the library calls any four channels
    };
    let rgb = profile.and_then(|p| to_srgb(&ink, layout, p, Layout::Rgb));
    let mut out = RgbaImage::new(w as u32, h as u32);
    for (i, p) in out.pixels_mut().enumerate() {
        let from = &ink[i * colours..][..colours];
        let [r, g, b] = match (&rgb, from) {
            (Some(rgb), _) => [rgb[i * 3], rgb[i * 3 + 1], rgb[i * 3 + 2]],
            (_, [c, m, y, k]) => [c, m, y].map(|v| ((255 - u32::from(*v)) * (255 - u32::from(*k)) / 255) as u8),
            (_, [r, g, b]) => [*r, *g, *b],
            _ => [from[0]; 3],
        };
        p.0 = [r, g, b, alpha(i)];
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// One pixel row per entry of `planes`, the way Photoshop writes a file of that width.
    fn file(mode: u16, depth: u16, clear: bool, whole: u8, packed: bool, planes: &[&[u8]]) -> Vec<u8> {
        let step = usize::from(depth / 8);
        let w = planes[0].len() / step;
        let mut f = b"8BPS\0\x01\0\0\0\0\0\0".to_vec();
        f.extend((planes.len() as u16).to_be_bytes());
        f.extend(1_u32.to_be_bytes());
        f.extend((w as u32).to_be_bytes());
        f.extend([depth.to_be_bytes(), mode.to_be_bytes()].concat());
        f.extend(0_u32.to_be_bytes());
        let notes = [b"8BIM\x04\x21\x03abc\0\0\0\x05\0\0\0\x01".as_slice(), &[whole, 0]].concat();
        f.extend((notes.len() as u32).to_be_bytes());
        f.extend(notes);
        let count: i16 = if clear { -1 } else { 1 };
        let layers = if depth == 8 {
            [&2_u32.to_be_bytes()[..], &count.to_be_bytes()].concat()
        } else {
            [b"\0\0\0\0\0\0\0\08BIMPatt\0\0\0\x01x\0\0\08BIMLr16\0\0\0\x02".as_slice(), &count.to_be_bytes()].concat()
        };
        f.extend((layers.len() as u32).to_be_bytes());
        f.extend(layers);
        f.extend([0, u8::from(packed)]);
        if packed {
            planes.iter().for_each(|p| f.extend((p.len() as u16 + 1).to_be_bytes()));
        }
        for p in planes {
            if packed {
                f.push(p.len() as u8 - 1);
            }
            f.extend_from_slice(p);
        }
        f
    }

    #[test]
    fn the_flat_copy_comes_out_in_every_kind_of_file() {
        let px = |f: Vec<u8>| read(&f).unwrap().into_raw();
        let rgb: &[&[u8]] = &[&[200, 0], &[10, 0], &[30, 255]];
        for packed in [false, true] {
            assert_eq!(px(file(3, 8, false, 1, packed, rgb)), [200, 10, 30, 255, 0, 0, 255, 255]);
        }
        // Half-clear black lies on white as grey, and must come back as black.
        let half: &[&[u8]] = &[&[127, 255], &[127, 255], &[127, 255], &[128, 0]];
        assert_eq!(px(file(3, 8, true, 1, true, half)), [0, 0, 0, 128, 255, 255, 255, 0]);
        // A fourth channel is only transparency when the file says so: it may be a saved selection.
        assert_eq!(px(file(3, 8, false, 1, true, half))[3], 255);
        let deep: &[&[u8]] = &[&[200, 7], &[10, 7], &[30, 7], &[255, 255]];
        assert_eq!(px(file(3, 16, true, 1, true, deep)), [200, 10, 30, 255]);
        assert_eq!(px(file(1, 8, false, 1, false, &[&[90]])), [90, 90, 90, 255]);
        // Ink is stored upside down: 255 is none.
        assert_eq!(px(file(4, 8, false, 1, false, &[&[255], &[0], &[0], &[255]])), [255, 0, 0, 255]);
    }

    #[test]
    fn what_cannot_be_read_says_what_to_do() {
        let rgb: &[&[u8]] = &[&[1], &[2], &[3]];
        assert!(read(&file(3, 8, false, 0, true, rgb)).unwrap_err().contains("Maximize"));
        assert!(read(&file(9, 8, false, 1, true, rgb)).unwrap_err().contains("RGB Color"));
        assert!(read(b"hello").is_err());
        let whole = file(3, 8, true, 1, true, &[&[1, 2], &[3, 4], &[5, 6], &[7, 8]]);
        for n in 0..whole.len() {
            assert!(read(&whole[..n]).is_err(), "cut at {n}");
        }
    }

    #[test]
    fn packed_rows_repeat_and_copy() {
        let mut out = [0; 7];
        unpack(Bytes(&[2, 1, 2, 3, 128, 253, 9]), &mut out).unwrap();
        assert_eq!(out, [1, 2, 3, 9, 9, 9, 9]);
        assert!(unpack(Bytes(&[200, 1]), &mut out).is_none(), "a run past the end of the row");
    }
}
