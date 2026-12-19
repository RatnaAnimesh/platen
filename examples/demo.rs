//! Writes the demo project used for the documentation: `cargo run --example demo DIR`.

use platen::link;
use platen::prep::{Edges, Prep};
use platen::products::{self, Method};
use platen::project::{Dye, Item, Layer, Project, SAMPLE};
use platen::study::Study;

fn main() -> Result<(), String> {
    let dir = std::path::PathBuf::from(std::env::args().nth(1).expect("give a folder"));
    std::fs::create_dir_all(dir.join("art")).map_err(|e| e.to_string())?;
    std::fs::write(dir.join(SAMPLE.0), SAMPLE.1).map_err(|e| e.to_string())?;
    let img = link::read(&dir.join(SAMPLE.0), 1600)?;
    let seen = Study::new(&img, img.width(), img.height(), true).visible;
    let mut p = Project::sample();
    let tee = p.item_mut();
    let back =
        Layer { method: Method::Screen, ..tee.place(SAMPLE.0, tee.layers[0].aspect, seen, &tee.product().areas[1]) };
    tee.layers[0].width = 14.0;
    tee.layers[0].align(seen, glam::vec2(9.0, 3.0));
    tee.layers[0].prep = Prep { knockout: true, edges: Edges::Halftone, ..Default::default() };
    tee.layers.push(back);
    for id in ["hoodie", "tote", "mug", "cap", "sticker", "poster"] {
        p.show(products::find(id).unwrap(), |_| seen);
    }
    let _: &Item = p.item();
    if let Some(h) = p.items.iter_mut().find(|i| i.product == "hoodie") {
        h.color = h.product().colors.iter().find(|c| c.name == "Navy").map(Dye::from).unwrap();
    }
    p.current = 0;
    p.save(&dir)
}
