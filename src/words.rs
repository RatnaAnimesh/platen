//! Words set in a font and kept as outlines, so that they look and print the same on every computer.

use crate::art::INSTALLED;
use crate::print::hex;
use resvg::usvg::{self, fontdb};
use serde::{Deserialize, Serialize};
use skrifa::MetadataProvider;
use std::f32::consts::TAU;
use std::fmt::Write;

/// How large letters are in the drawing. Only their shape matters: how large they are printed is the layer's business.
const EM: f32 = 100.0;
/// The most of a circle that words go round, so that the last letter stays clear of the first.
const ROUND: f32 = 0.96;
/// Stands there until something is typed.
const EMPTY: &str = "Words";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Style {
    #[default]
    Plain,
    Outline,
    Hollow,
    Shadow,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Lines {
    Left,
    #[default]
    Centre,
    Right,
    /// Every line as wide as the widest.
    Block,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Words {
    pub text: String,
    pub font: String,
    pub weight: u16,
    pub slant: bool,
    pub ink: [u8; 3],
    pub style: Style,
    /// The colour of the outline or the shadow.
    pub second: [u8; 3],
    /// How thick the outline is, or how far off the shadow, in hundredths of the letters' size.
    pub thick: f32,
    pub lines: Lines,
    /// Room between letters, and between lines, in hundredths of the letters' size.
    pub apart: f32,
    pub lead: f32,
    /// How far round a circle: 1 over the top, -1 along the bottom, 0 straight.
    pub bend: f32,
}

impl Default for Words {
    fn default() -> Self {
        Self {
            text: String::new(),
            font: "Barlow".into(),
            weight: 700,
            slant: false,
            ink: [0x22, 0x22, 0x24],
            style: Style::Plain,
            second: [0xC8, 0xA2, 0x5A],
            thick: 6.0,
            lines: Lines::Centre,
            apart: 0.0,
            lead: 30.0,
            bend: 0.0,
        }
    }
}

/// A drawing of words, cropped to what can be seen of them.
pub struct Set {
    pub svg: String,
    pub width: f32,
    pub height: f32,
}

fn escape(text: &str) -> String {
    let safe = text.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;");
    safe.chars().filter(|c| !c.is_control()).collect()
}

fn read(svg: &str) -> Option<usvg::Tree> {
    crate::art::tree(svg.as_bytes(), None).ok()
}

/// What is drawn, as left, top, width and height.
fn drawn(tree: &usvg::Tree) -> Option<[f32; 4]> {
    let b = tree.root().abs_layer_bounding_box();
    let b = b.filter(|_| tree.root().has_children())?;
    Some([b.x(), b.y(), b.width(), b.height()])
}

fn page([x, y, w, h]: [f32; 4], inside: &str) -> String {
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}" height="{h}" viewBox="{x} {y} {w} {h}">{inside}</svg>"#
    )
}

impl Words {
    fn rows(&self) -> Vec<&str> {
        let text = self.text.trim_end();
        if text.trim().is_empty() { vec![EMPTY] } else { text.lines().collect() }
    }

    fn face(&self, size: f32) -> String {
        format!(
            r#"font-family="{}" font-weight="{}" font-style="{}" font-size="{size}" letter-spacing="{}" xml:space="preserve""#,
            escape(&self.font),
            self.weight,
            if self.slant { "italic" } else { "normal" },
            self.apart / 100.0 * size,
        )
    }

    /// The drawing, or nothing when no font here has any of these letters.
    pub fn set(&self) -> Option<Set> {
        const SHEET: [f32; 4] = [0.0, 0.0, 1000.0, 1000.0];
        let rows = self.rows();
        // Each line's box around where it starts: how wide, how far up and how far down.
        let measure = |text: &str| {
            let one = page(SHEET, &format!(r#"<text {}>{}</text>"#, self.face(EM), escape(text)));
            read(&one).and_then(|t| drawn(&t)).map_or([0.0; 3], |[_, y, w, h]| [w, -y, y + h])
        };
        let boxes: Vec<[f32; 3]> = rows.iter().map(|t| measure(t)).collect();
        let tall = Some(measure("H")[1]).filter(|t| *t > 0.0).unwrap_or(EM * 0.72);
        let wide = |i: usize| boxes[i][0];
        let widest = (0..rows.len()).map(wide).fold(1.0, f32::max);
        let block = self.lines == Lines::Block;
        // An empty line has no width to fill.
        let size = |i: usize| if block && wide(i) > 0.0 { EM * (widest / wide(i)).min(12.0) } else { EM };
        let mut at = 0.0;
        let base: Vec<f32> = (0..rows.len())
            .map(|i| {
                let gap = self.lead / 100.0 * EM;
                // In a block the gaps are what the eye compares; elsewhere it is the lines the letters stand on.
                at += match i {
                    0 => 0.0,
                    _ if block => (boxes[i - 1][2] * size(i - 1) + boxes[i][1] * size(i)) / EM + gap,
                    _ => tall + gap,
                };
                at
            })
            .collect();

        let bend = self.bend.clamp(-1.0, 1.0);
        let turn = bend.abs() * TAU * ROUND;
        let over = bend > 0.0;
        // Over the top, each line is on a smaller circle than the one above it, and must still fit there.
        let radius = |r: f32, i: usize| if over { r - base[i] } else { r + base[i] };
        // Along the bottom the letters lean together, so there it is their middles that need the room.
        let lean = if over { 0.0 } else { tall / 2.0 };
        // Whichever line needs the largest circle goes as far round as asked.
        let fits = |i: usize| wide(i) * size(i) / EM / turn + lean + if over { base[i] } else { -base[i] };
        let r = if turn > 0.01 { (0..rows.len()).map(fits).fold(1.0, f32::max) } else { 0.0 };

        let mut out = String::new();
        for (i, row) in rows.iter().enumerate().filter(|(i, _)| wide(*i) > 0.0) {
            let (face, text, y) = (self.face(size(i)), escape(row), base[i]);
            if r > 0.0 {
                // Round from the far side, so that the middle of the path is where the words' middle goes.
                let (c, own) = (if over { r } else { -r }, radius(r, i));
                let (far, near, way) = if over { (c + own, c - own, 1) } else { (c - own, c + own, 0) };
                let id = format!("line{i}");
                let _ = write!(
                    out,
                    r##"<defs><path id="{id}" d="M0 {far}A{own} {own} 0 0 {way} 0 {near}A{own} {own} 0 0 {way} 0 {far}"/></defs><text {face} text-anchor="middle"><textPath href="#{id}" startOffset="50%">{text}</textPath></text>"##
                );
            } else {
                let anchor = match self.lines {
                    Lines::Left => "start",
                    Lines::Right => "end",
                    Lines::Centre | Lines::Block => "middle",
                };
                let _ = write!(out, r#"<text x="0" y="{y}" {face} text-anchor="{anchor}">{text}</text>"#);
            }
        }
        let (ink, second, thick) = (hex(self.ink), hex(self.second), self.thick / 100.0 * EM);
        let all = match self.style {
            Style::Plain => format!(r#"<g fill="{ink}">{out}</g>"#),
            // Half of a line drawn around a letter lies under it.
            Style::Outline => format!(
                r#"<g fill="{ink}" stroke="{second}" stroke-width="{}" stroke-linejoin="round" paint-order="stroke">{out}</g>"#,
                thick * 2.0
            ),
            Style::Hollow => {
                format!(r#"<g fill="none" stroke="{ink}" stroke-width="{thick}" stroke-linejoin="round">{out}</g>"#)
            }
            Style::Shadow => {
                let under = out.replace("line", "under");
                format!(
                    r#"<g fill="{second}" transform="translate({thick} {thick})">{under}</g><g fill="{ink}">{out}</g>"#
                )
            }
        };
        let [x, y, w, h] = drawn(&read(&page(SHEET, &all))?)?;
        let edge = EM * 0.01; // a hair of air, or soft edges are cut off
        let frame = [x - edge, y - edge, w + edge * 2.0, h + edge * 2.0];
        let tree = read(&page(frame, &all))?;
        let tidy = usvg::WriteOptions { coordinates_precision: 3, transforms_precision: 5, ..Default::default() };
        Some(Set { svg: tree.to_string(&tidy), width: frame[2], height: frame[3] })
    }

    /// The first line, to call it by.
    pub fn title(&self) -> &str {
        self.rows().into_iter().map(str::trim).find(|r| !r.is_empty()).unwrap_or(EMPTY)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Font {
    pub name: String,
    /// The weights it comes in, lightest first.
    pub weights: Vec<u16>,
    pub slants: bool,
}

/// The fonts here that have every letter of a text, by name. The first time takes a moment.
/// A heart or a wave may come from another font.
pub fn fonts(text: &str) -> Vec<Font> {
    let mut letters: Vec<char> = text.chars().filter(|c| c.is_alphanumeric()).collect();
    letters.sort_unstable();
    letters.dedup();
    if letters.is_empty() {
        letters = EMPTY.chars().collect();
    }
    let mut all = std::collections::BTreeMap::<&str, Vec<&fontdb::FaceInfo>>::new();
    for f in INSTALLED.faces() {
        // The system keeps some to itself.
        if let Some((name, _)) = f.families.first().filter(|n| !n.0.starts_with('.')) {
            all.entry(name).or_default().push(f);
        }
    }
    let has = |f: &fontdb::FaceInfo| {
        let look = |data: &[u8], index| {
            skrifa::FontRef::from_index(data, index).is_ok_and(|f| {
                let map = f.charmap();
                // A font of signs puts them where letters belong, or says that it has no letters.
                !map.is_symbol() && letters.iter().all(|c| map.map(*c).is_some_and(|g| g.to_u32() != 0))
            })
        };
        INSTALLED.with_face_data(f.id, look).unwrap_or(false)
    };
    let mut out: Vec<Font> = all
        .into_iter()
        .filter(|(_, faces)| has(faces[0]))
        .map(|(name, faces)| {
            let mut weights: Vec<u16> = faces.iter().map(|f| f.weight.0).collect();
            weights.sort_unstable();
            weights.dedup();
            Font { name: name.into(), weights, slants: faces.iter().any(|f| f.style != fontdb::Style::Normal) }
        })
        .collect();
    out.sort_by_key(|f| f.name.to_lowercase());
    out
}

/// What a weight is called.
pub fn weight(w: u16) -> &'static str {
    ["Thin", "Extra light", "Light", "Regular", "Medium", "Semibold", "Bold", "Extra bold", "Black"]
        [(usize::from(w).saturating_sub(50) / 100).min(8)]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn size(w: &Words) -> (f32, f32) {
        let s = w.set().unwrap();
        (s.width, s.height)
    }

    #[test]
    fn words_become_outlines_cropped_to_what_shows() {
        let w = Words { text: "HIGH <TIDE> & \"CO\"".into(), ..Default::default() };
        let set = w.set().unwrap();
        assert!(!set.svg.contains("<text") && set.svg.contains("<path"), "no font is needed to draw it again");
        let img = crate::art::read_svg(set.svg.as_bytes(), None, 800).unwrap();
        assert!((img.width() as f32 / img.height() as f32 / (set.width / set.height) - 1.0).abs() < 0.02);
        let kept = crate::art::trim(&img).unwrap();
        assert!(kept.width() + 8 > img.width() && kept.height() + 8 > img.height(), "{:?}", kept.dimensions());
        assert_eq!(size(&Words::default()), size(&Words { text: " \n".into(), ..Default::default() }), "a stand-in");
    }

    #[test]
    fn lines_bends_and_styles_take_the_room_they_should() {
        let one = Words { text: "SUMMER".into(), ..Default::default() };
        let two = Words { text: "SUMMER\nOF".into(), ..one.clone() };
        let ((w1, h1), (w2, h2)) = (size(&one), size(&two));
        assert!((w1 - w2).abs() < 0.5 && h2 > h1 * 2.0, "{w1} {h1}, {w2} {h2}");
        let block = size(&Words { lines: Lines::Block, ..two.clone() });
        assert!((block.0 / w2 - 1.0).abs() < 0.06 && block.1 > h2 * 1.4, "the short line is as wide: {block:?}");
        let outlined = size(&Words { style: Style::Outline, thick: 10.0, ..one.clone() });
        assert!((outlined.0 - w1 - 20.0).abs() < 1.5, "{outlined:?}");
        for bend in [0.5, -0.5] {
            let (w, h) = size(&Words { bend, ..one.clone() });
            assert!(w < w1 * 1.05 && h > h1 * 1.5, "{bend}: {w} {h}");
        }
        // All the way round, however many lines: nothing falls off the end of its circle.
        for text in ["ALL THE WAY ROUND AND BACK", "ALL THE WAY ROUND\nAND ONCE MORE INSIDE"] {
            let flat = Words { text: text.into(), ..Default::default() };
            let letters = |w: &Words| w.set().unwrap().svg.matches('M').count();
            for bend in [1.0, -1.0] {
                let round = Words { bend, ..flat.clone() };
                assert!(letters(&round) >= letters(&flat), "{text} {bend}");
                let (w, h) = size(&round);
                assert!((w / h - 1.0).abs() < 0.2 || text.contains('\n'), "{text} {bend}: {w} {h}");
            }
        }
    }

    #[test]
    fn only_fonts_that_have_the_letters_are_offered() {
        let all = fonts("");
        let ours = all.iter().find(|f| f.name == "Barlow").expect("it comes with Platen");
        assert!(ours.weights.contains(&600));
        assert!(all.iter().all(|f| !f.name.starts_with('.')));
        assert!(!fonts("\u{0928}\u{092E}").iter().any(|f| f.name == "Barlow"), "it has no Devanagari");
        assert_eq!((weight(100), weight(400), weight(700), weight(950)), ("Thin", "Regular", "Bold", "Black"));
    }
}
