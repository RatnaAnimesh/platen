use platen::words::*;
fn main() {
    let t = std::time::Instant::now();
    let f = fonts("Summer");
    eprintln!("fonts {} in {:?}", f.len(), t.elapsed());
    let w = |text: &str, font: &str| Words { text: text.into(), font: font.into(), ..Default::default() };
    let all = [
        w("SUMMER\nOF\n1998", "Impact"),
        Words { lines: Lines::Block, lead: 14.0, ..w("SUMMER\nOF\nNINETY EIGHT", "Impact") },
        Words { bend: 0.4, ..w("KERALA SURF CLUB", "Futura") },
        Words { bend: -0.3, style: Style::Outline, ..w("KERALA SURF CLUB", "Futura") },
        Words { bend: 1.0, apart: 6.0, ..w("ALL THE WAY ROUND • AND BACK •\nINNER RING", "Barlow") },
        Words { bend: -1.0, ..w("ALL THE WAY ROUND • AND BACK •\nOUTER RING", "Barlow") },
        Words { style: Style::Hollow, thick: 3.0, ..w("Hollow", "Didot") },
        Words { style: Style::Shadow, slant: true, ..w("Shadow", "Georgia") },
        w("SURF 🌊 ❤ 你好", "Impact"),
        Words { lines: Lines::Left, ..w("left &\n\n  aligned", "Snell Roundhand") },
        Words { bend: 0.12, lead: 10.0, ..w("NIGHT\nSWIM", "Copperplate") },
        w("fi ffl Vägen", "Baskerville"),
    ];
    let mut sheet = image::RgbaImage::from_pixel(1600, 1200, image::Rgba([225, 222, 214, 255]));
    for (i, w) in all.iter().enumerate() {
        let t = std::time::Instant::now();
        let s = w.set().unwrap();
        let laid = t.elapsed();
        let wide = (380.0 * (s.width / s.height).min(1.0)) as u32;
        let img = platen::art::read_svg(s.svg.as_bytes(), None, wide).unwrap();
        eprintln!("{} set {laid:?} all {:?} {}", w.title(), t.elapsed(), s.svg.len());
        image::imageops::overlay(&mut sheet, &img, (i as i64 % 4) * 400 + 10, (i as i64 / 4) * 400 + 10);
    }
    sheet.save(std::env::args().nth(1).unwrap()).unwrap();
}
