//! Draws what Platen's designer thinks of, on a hoodie as the app shows it, for a judge to look at.

use platen::art;
use platen::designer::{self, ASKED, FIELDS, Plan};
use platen::products;
use platen::project::{Item, scene};
use platen::render::{Camera, Renderer};
use rayon::prelude::*;
use std::io::{BufRead, Write};

/// `--design SIZE YAW,YAW…`: says what there is to decide, as a line of JSON. Then it reads lines of plans, each with the
/// seed to draw it with, answers with every picture of every plan as RGB bytes, and so on until its input ends. Of a plan
/// that has only what a person says, the app's designer decides the rest.
pub fn run(args: &[String]) -> Result<(), String> {
    let [size, yaws] = args else { return Err("--design SIZE YAW,YAW…".into()) };
    let size: u32 = size.parse().map_err(|_| "the size is a number")?;
    let yaws: Vec<f32> =
        yaws.split(',').map(|y| y.parse().map_err(|_| "a yaw is a number")).collect::<Result<_, _>>()?;
    let blank = Item::new(products::find("hoodie").ok_or("the app has a hoodie")?);
    let mut r = Renderer::headless()?;
    let mut to = std::io::stdout().lock();
    let text = |e: serde_json::Error| e.to_string();
    writeln!(to, "{}", serde_json::to_string(&FIELDS).map_err(text)?).map_err(|e| e.to_string())?;
    to.flush().map_err(|e| e.to_string())?;
    for line in std::io::stdin().lock().lines() {
        let orders: Vec<(Vec<u8>, u64)> = serde_json::from_str(&line.map_err(|e| e.to_string())?).map_err(text)?;
        let work: Vec<_> = orders
            .par_iter()
            .map(|(plan, seed)| {
                let plan = Plan::try_from(&plan[..]).unwrap_or_else(|_| {
                    let wish: [Option<u8>; ASKED] = std::array::from_fn(|i| plan.get(i).copied());
                    designer::think(wish, *seed)
                });
                let work = designer::draw(&plan, *seed);
                let mut item = blank.clone();
                work.dress(&mut item, |i| i.to_string());
                // The picture shows about 110 cm of garment.
                let film = |p: &designer::Print| {
                    let wide = (p.size.x / 110.0 * size as f32 * 1.4) as u32;
                    art::read_svg(p.svg.as_bytes(), None, wide.clamp(48, 4096)).map(|i| art::texture(&i))
                };
                Ok((item, work.prints.iter().map(film).collect::<Result<Vec<_>, String>>()?))
            })
            .collect::<Result<_, String>>()?;
        for (item, films) in &work {
            for (i, film) in films.iter().enumerate() {
                r.set_art(i as u64, film);
            }
            for yaw in &yaws {
                let mut s = scene(item, Camera { yaw: *yaw, ..Camera::default() }, |l| l.file.parse().ok());
                s.backdrop = Some([0xEE, 0xEE, 0xEC]);
                let img = r.image(&s, size, size)?;
                let flat: Vec<u8> = img.as_raw().chunks_exact(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
                to.write_all(&flat).map_err(|e| e.to_string())?;
            }
        }
        to.flush().map_err(|e| e.to_string())?;
    }
    Ok(())
}
