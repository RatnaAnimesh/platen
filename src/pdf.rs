//! Just enough PDF for film positives and spec sheets: true-size pages, pictures, rules and text.
//! Pages are laid out in centimetres from the top left.

use flate2::{Compression, write::ZlibEncoder};
use image::RgbImage;
use std::fmt::Write as _;
use std::io::Write as _;

const PT: f32 = 72.0 / 2.54;

#[derive(Default)]
pub struct Pdf {
    /// Finished objects, numbered from 4; 1 to 3 are the catalogue, page list and resources.
    objects: Vec<Vec<u8>>,
    pages: Vec<usize>,
    images: Vec<usize>,
}

/// A picture stored in the document.
#[derive(Clone, Copy)]
pub struct Image(usize);

pub struct Page {
    width: f32,
    height: f32,
    ops: String,
}

fn deflate(data: &[u8]) -> Vec<u8> {
    let mut z = ZlibEncoder::new(Vec::new(), Compression::default());
    z.write_all(data).expect("writing to memory");
    z.finish().expect("writing to memory")
}

fn rgb(c: [u8; 3]) -> String {
    let [r, g, b] = c.map(|v| f32::from(v) / 255.0);
    format!("{r:.4} {g:.4} {b:.4}")
}

/// shortcut: Western European letters only, embed a font when someone needs other scripts.
fn encode(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        let code = match c {
            '(' | ')' | '\\' => {
                out.push('\\');
                c as u32
            }
            '–' => 0x96,
            '—' => 0x97,
            '‘' => 0x91,
            '’' => 0x92,
            '“' => 0x93,
            '”' => 0x94,
            '•' => 0x95,
            '…' => 0x85,
            '€' => 0x80,
            ' '..='~' | '\u{a0}'..='ÿ' => c as u32,
            _ => '?' as u32,
        };
        if code < 128 {
            out.push(code as u8 as char);
        } else {
            let _ = write!(out, "\\{code:03o}");
        }
    }
    out
}

impl Pdf {
    fn add(&mut self, head: &str, data: &[u8]) -> usize {
        let mut o = format!("<<{head}/Length {}>>\nstream\n", data.len()).into_bytes();
        o.extend_from_slice(data);
        o.extend_from_slice(b"\nendstream");
        self.objects.push(o);
        self.objects.len() + 3
    }

    pub fn picture(&mut self, img: &RgbImage) -> Image {
        let mut jpeg = vec![];
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpeg, 90).encode_image(img).expect("writing to memory");
        let (w, h) = img.dimensions();
        let head = format!(
            "/Type/XObject/Subtype/Image/Width {w}/Height {h}/ColorSpace/DeviceRGB/BitsPerComponent 8/Filter/DCTDecode"
        );
        let id = self.add(&head, &jpeg);
        self.images.push(id);
        Image(id)
    }

    /// A one-bit stencil: ink where `mask` is true, in whatever colour it is drawn with.
    pub fn stencil(&mut self, mask: &[bool], width: usize) -> Image {
        let mut bits = Vec::with_capacity(mask.len() / 8 + mask.len() / width);
        for row in mask.chunks_exact(width) {
            bits.extend(row.chunks(8).map(|c| c.iter().enumerate().fold(0_u8, |b, (i, m)| b | u8::from(*m) << (7 - i))));
        }
        let head = format!(
            "/Type/XObject/Subtype/Image/ImageMask true/Decode[1 0]/Width {width}/Height {}/BitsPerComponent 1/Filter/FlateDecode",
            mask.len() / width
        );
        let id = self.add(&head, &deflate(&bits));
        self.images.push(id);
        Image(id)
    }

    pub fn page(&mut self, page: Page) {
        let content = self.add("/Filter/FlateDecode", &deflate(page.ops.as_bytes()));
        self.objects.push(
            format!(
                "<</Type/Page/Parent 2 0 R/Resources 3 0 R/MediaBox[0 0 {:.3} {:.3}]/Contents {content} 0 R>>",
                page.width * PT,
                page.height * PT
            )
            .into_bytes(),
        );
        self.pages.push(self.objects.len() + 3);
    }

    pub fn finish(self) -> Vec<u8> {
        let kids: String = self.pages.iter().map(|p| format!("{p} 0 R ")).collect();
        let images: String = self.images.iter().map(|i| format!("/I{i} {i} 0 R")).collect();
        let font = |n: &str| format!("<</Type/Font/Subtype/Type1/BaseFont/{n}/Encoding/WinAnsiEncoding>>");
        let head = [
            "<</Type/Catalog/Pages 2 0 R>>".to_string(),
            format!("<</Type/Pages/Kids[{kids}]/Count {}>>", self.pages.len()),
            format!("<</Font<</F0 {}/F1 {}>>/XObject<<{images}>>>>", font("Helvetica"), font("Helvetica-Bold")),
        ];
        let mut out = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
        let mut at = vec![];
        for (i, o) in head.into_iter().map(String::into_bytes).chain(self.objects).enumerate() {
            at.push(out.len());
            out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
            out.extend_from_slice(&o);
            out.extend_from_slice(b"\nendobj\n");
        }
        let xref = out.len();
        let _ = write!(out, "xref\n0 {}\n0000000000 65535 f \n", at.len() + 1);
        for a in &at {
            let _ = write!(out, "{a:010} 00000 n \n");
        }
        let _ = write!(out, "trailer\n<</Size {}/Root 1 0 R>>\nstartxref\n{xref}\n%%EOF\n", at.len() + 1);
        out
    }
}

impl Page {
    pub fn new(width: f32, height: f32) -> Self {
        Self { width, height, ops: String::new() }
    }

    fn at(&self, x: f32, y: f32) -> String {
        format!("{:.3} {:.3}", x * PT, (self.height - y) * PT)
    }

    /// `y` is the baseline; `size` is in points.
    pub fn text(&mut self, x: f32, y: f32, size: f32, bold: bool, color: [u8; 3], s: &str) {
        let at = self.at(x, y);
        let _ = writeln!(self.ops, "BT {} rg /F{} {size} Tf {at} Td ({}) Tj ET", rgb(color), u8::from(bold), encode(s));
    }

    pub fn rect(&mut self, x: f32, y: f32, w: f32, h: f32, fill: Option<[u8; 3]>, line: Option<[u8; 3]>) {
        let at = self.at(x, y + h);
        let paint = match (fill, line) {
            (Some(_), Some(_)) => "B",
            (Some(_), None) => "f",
            _ => "S",
        };
        let fill = fill.map(|c| format!("{} rg ", rgb(c))).unwrap_or_default();
        let line = line.map(|c| format!("{} RG 0.5 w ", rgb(c))).unwrap_or_default();
        let _ = writeln!(self.ops, "{fill}{line}{at} {:.3} {:.3} re {paint}", w * PT, h * PT);
    }

    pub fn line(&mut self, a: (f32, f32), b: (f32, f32), points: f32, color: [u8; 3]) {
        let (a, b) = (self.at(a.0, a.1), self.at(b.0, b.1));
        let _ = writeln!(self.ops, "{} RG {points} w {a} m {b} l S", rgb(color));
    }

    /// The target printers line their screens up by.
    pub fn registration(&mut self, x: f32, y: f32) {
        const INK: [u8; 3] = [0; 3];
        self.line((x - 0.6, y), (x + 0.6, y), 0.5, INK);
        self.line((x, y - 0.6), (x, y + 0.6), 0.5, INK);
        let (r, k) = (0.35, 0.35 * 0.5523);
        let p = |dx: f32, dy: f32| self.at(x + dx, y + dy);
        let path = [
            format!("{} m", p(r, 0.0)),
            format!("{} {} {} c", p(r, k), p(k, r), p(0.0, r)),
            format!("{} {} {} c", p(-k, r), p(-r, k), p(-r, 0.0)),
            format!("{} {} {} c", p(-r, -k), p(-k, -r), p(0.0, -r)),
            format!("{} {} {} c S", p(k, -r), p(r, -k), p(r, 0.0)),
        ];
        let _ = writeln!(self.ops, "{}", path.join(" "));
    }

    pub fn image(&mut self, img: Image, x: f32, y: f32, w: f32, h: f32, ink: [u8; 3]) {
        let at = self.at(x, y + h);
        let _ = writeln!(self.ops, "q {} rg {:.3} 0 0 {:.3} {at} cm /I{} Do Q", rgb(ink), w * PT, h * PT, img.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_cross_reference_points_at_its_object() {
        let mut pdf = Pdf::default();
        let a = pdf.stencil(&[true, false, true, false, true, false, true, false, true], 3);
        let b = pdf.picture(&RgbImage::new(4, 4));
        let mut page = Page::new(10.0, 5.0);
        page.image(a, 1.0, 1.0, 3.0, 3.0, [0; 3]);
        page.image(b, 5.0, 1.0, 3.0, 3.0, [0; 3]);
        page.text(1.0, 1.0, 9.0, true, [0; 3], "Café (30 × 40 cm) – “ok” 漢");
        page.registration(5.0, 2.0);
        pdf.page(page);
        let out = pdf.finish();
        let find = |s: &[u8]| out.windows(s.len()).rposition(|w| w == s).unwrap();
        let start = find(b"startxref\n") + 10;
        let xref: usize = std::str::from_utf8(&out[start..]).unwrap().lines().next().unwrap().parse().unwrap();
        assert!(out[xref..].starts_with(b"xref\n"));
        let table = std::str::from_utf8(&out[xref..start]).unwrap();
        let rows: Vec<&str> = table.lines().skip(3).take_while(|l| l.ends_with("n ")).collect();
        assert_eq!(rows.len(), 7);
        for (i, r) in rows.iter().enumerate() {
            let at: usize = r[..10].parse().unwrap();
            assert!(out[at..].starts_with(format!("{} 0 obj", i + 1).as_bytes()));
        }
        assert_eq!(encode("é×()漢"), "\\351\\327\\(\\)?");
    }
}
