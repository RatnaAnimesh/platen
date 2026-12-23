//! A garment to turn round, for people who do not have Platen: a page that needs nothing else, and a moving picture.

use crate::export::dressed;
use crate::print::{hex, needs_underbase};
use crate::project::{Dye, Item};
use crate::render::{Camera, Renderer};
use crate::shelf::Shelf;
use base64::Engine as _;
use base64::prelude::BASE64_STANDARD;
use image::codecs::gif::{GifEncoder, Repeat};
use image::codecs::jpeg::JpegEncoder;
use image::{Delay, Frame, RgbImage, RgbaImage};
use rayon::prelude::*;
use std::f32::consts::TAU;

/// Pictures in a turn: enough for the hand not to notice the steps.
pub const STEPS: usize = 36;
const SIDE: u32 = 720;

/// Every side of it, beginning at the front.
pub fn round(
    r: &mut Renderer,
    shelf: &mut Shelf,
    item: &Item,
    dye: &Dye,
    backdrop: [u8; 3],
) -> Result<Vec<RgbaImage>, String> {
    let mut s = dressed(r, shelf, item, dye, Camera::default())?;
    s.backdrop = Some(backdrop);
    let turn = |n: usize| Camera { yaw: n as f32 / STEPS as f32 * TAU, ..Default::default() };
    (0..STEPS)
        .map(|n| {
            s.camera = turn(n);
            r.image(&s, SIDE, SIDE)
        })
        .collect()
}

/// One page with every colour in it. It asks the internet for nothing.
pub fn page(title: &str, backdrop: [u8; 3], colours: &[(&Dye, Vec<RgbaImage>)]) -> String {
    let pack = |img: &RgbaImage| {
        let img = RgbImage::from_fn(img.width(), img.height(), |x, y| {
            let p = img.get_pixel(x, y);
            image::Rgb([p[0], p[1], p[2]])
        });
        let mut out = vec![];
        JpegEncoder::new_with_quality(&mut out, 82).encode_image(&img).expect("writing to memory");
        BASE64_STANDARD.encode(out)
    };
    let packed: Vec<Vec<String>> = colours.iter().map(|(_, all)| all.par_iter().map(pack).collect()).collect();
    let list: Vec<_> = colours
        .iter()
        .zip(&packed)
        .map(|((d, _), shots)| serde_json::json!({ "name": d.name, "rgb": hex(d.rgb), "shots": shots }))
        .collect();
    // Names are anybody's text: none of it may close the script or open a tag.
    let list = serde_json::to_string(&list).expect("plain data").replace('<', "\\u003c");
    let title = title.replace('&', "&amp;").replace('<', "&lt;").replace('"', "&quot;");
    let ink = if needs_underbase(backdrop) { "#fff" } else { "#161616" };
    let parts = [
        ("{back}", hex(backdrop)),
        ("{ink}", ink.into()),
        ("{side}", SIDE.to_string()),
        ("{still}", packed.first().and_then(|p| p.first()).cloned().unwrap_or_default()),
        ("{colours}", list),
        ("{title}", title), // last, so that a name cannot ask for any of the others
    ];
    parts.iter().fold(include_str!("spin.html").to_string(), |page, (from, to)| page.replace(from, to))
}

/// The same turn as a picture that moves, for chats and posts.
pub fn moving(shots: &[RgbaImage]) -> Result<Vec<u8>, String> {
    let small: Vec<Frame> = shots
        .par_iter()
        .map(|img| {
            let img = image::imageops::thumbnail(img, SIDE * 2 / 3, SIDE * 2 / 3);
            Frame::from_parts(img, 0, 0, Delay::from_numer_denom_ms(100, 1))
        })
        .collect();
    let mut out = vec![];
    let mut gif = GifEncoder::new_with_speed(&mut out, 10);
    gif.set_repeat(Repeat::Infinite).and_then(|()| gif.encode_frames(small)).map_err(|e| e.to_string())?;
    drop(gif);
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_page_stands_alone_and_names_cannot_break_out_of_it() {
        let shot = |v: u8| RgbaImage::from_pixel(16, 16, image::Rgba([v, 90, 40, 255]));
        let dye = |name: &str| Dye { name: name.into(), rgb: [200, 90, 40], heather: false };
        let (a, b) = (dye("Rust"), dye("</script><script>alert(1)</script>"));
        let all = [(&a, vec![shot(200), shot(100)]), (&b, vec![shot(10), shot(20)])];
        let page = page("Tom & \"Jo\" <b> {colours}", [20, 20, 30], &all);
        assert_eq!(page.matches("</script>").count(), 1);
        assert!(page.contains("<title>Tom &amp; &quot;Jo&quot; &lt;b> {colours}</title>"));
        assert!(!page.contains("http") && !page.contains("{back}") && page.contains("color:#fff"));
        let data = page.split("const COLOURS = ").nth(1).unwrap().lines().next().unwrap().trim_end_matches(';');
        let data: serde_json::Value = serde_json::from_str(data).unwrap();
        assert_eq!((data.as_array().unwrap().len(), data[1]["shots"].as_array().unwrap().len()), (2, 2));
        let first = BASE64_STANDARD.decode(data[0]["shots"][0].as_str().unwrap()).unwrap();
        assert!(image::load_from_memory(&first).unwrap().to_rgb8().get_pixel(8, 8)[0].abs_diff(200) < 6);
    }

    #[test]
    fn a_moving_picture_has_every_step_and_goes_on() {
        let shots: Vec<_> = (0..5).map(|n| RgbaImage::from_pixel(720, 720, image::Rgba([n * 50, 9, 9, 255]))).collect();
        let gif = moving(&shots).unwrap();
        let read = image::codecs::gif::GifDecoder::new(std::io::Cursor::new(&gif)).unwrap();
        assert_eq!(image::AnimationDecoder::into_frames(read).count(), 5);
        assert!(gif.windows(11).any(|w| w == b"NETSCAPE2.0"));
    }
}
