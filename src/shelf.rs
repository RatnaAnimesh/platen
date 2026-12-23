//! Artwork that has been opened, kept for as long as its file does not change.

use crate::art::{self, PREVIEW_MAX};
use crate::link;
use crate::prep;
use crate::project::{Dye, Item, Layer, art_path};
use crate::render::{Renderer, Texture};
use crate::study::Study;
use image::RgbaImage;
use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};
use std::path::{Path, PathBuf};
use std::sync::Arc;

pub struct Art {
    /// At most `PREVIEW_MAX` pixels a side.
    pub image: RgbaImage,
    pub study: Study,
    /// Identifies these exact pixels.
    pub stamp: u64,
}

/// Changes whenever the file is rewritten.
pub fn stamp(path: &Path) -> u64 {
    let mut h = DefaultHasher::new();
    path.hash(&mut h);
    if let Ok(m) = std::fs::metadata(path) {
        (m.len(), m.modified().ok()).hash(&mut h);
    }
    h.finish()
}

impl Art {
    pub fn open(path: &Path) -> Result<Self, String> {
        // Taken first: if the file is saved again while it is being read, the next look notices.
        let stamp = stamp(path);
        let mut art = Self::new(link::read(path, PREVIEW_MAX)?, link::is_vector(path), stamp);
        art.study.missing_fonts = art::missing_fonts(path);
        Ok(art)
    }

    pub fn new(img: RgbaImage, vector: bool, stamp: u64) -> Self {
        let (w, h) = img.dimensions();
        let study = Study::new(&art::fit(&img, 2048), w, h, vector);
        let image = if w.max(h) > PREVIEW_MAX { art::fit(&img, PREVIEW_MAX) } else { img };
        Self { image, study, stamp }
    }

    /// The exact inks a layer prints with, before swaps.
    pub fn palette(&self, layer: &Layer) -> Vec<[u8; 3]> {
        self.study.histogram.palette(layer.prep_for(&self.study).inks as usize)
    }

    /// Identifies how a layer looks: same key, same picture.
    pub fn key(&self, layer: &Layer, ground: [u8; 3]) -> u64 {
        let prep = layer.prep_for(&self.study);
        let mut h = DefaultHasher::new();
        (self.stamp, layer.flip).hash(&mut h);
        if !prep.is_plain() {
            format!("{prep:?}").hash(&mut h);
            let dots = prep.blend || prep.edges == prep::Edges::Halftone;
            ((dots as u32) * (layer.width * 10.0) as u32).hash(&mut h);
            prep.knockout.then_some(ground).hash(&mut h);
        }
        h.finish()
    }

    /// The layer as it will look in print, ready for the renderer.
    pub fn texture(&self, layer: &Layer, ground: [u8; 3]) -> Texture {
        let prep = layer.prep_for(&self.study);
        if prep.is_plain() {
            return if layer.flip {
                art::texture(&layer.facing(self.image.clone()))
            } else {
                art::texture(&self.image)
            };
        }
        let px = self.image.width() as f32 / layer.width;
        art::texture(&prep::apply(layer.facing(self.image.clone()), &prep, &self.palette(layer), ground, px))
    }
}

/// Opens art on demand, for the command line and exports.
pub struct Shelf {
    pub dir: PathBuf,
    art: HashMap<String, Arc<Art>>,
}

impl Shelf {
    pub fn new(dir: &Path) -> Self {
        Self { dir: dir.into(), art: HashMap::new() }
    }

    pub fn path(&self, file: &str) -> Result<PathBuf, String> {
        art_path(&self.dir, file).ok_or_else(|| format!("{file} is outside the project folder"))
    }

    pub fn get(&mut self, file: &str) -> Result<Arc<Art>, String> {
        if let Some(a) = self.art.get(file) {
            return Ok(a.clone());
        }
        let art = Arc::new(Art::open(&self.path(file)?)?);
        self.art.insert(file.into(), art.clone());
        Ok(art)
    }

    pub fn known(&self, file: &str) -> Option<Arc<Art>> {
        self.art.get(file).cloned()
    }

    /// Hand the renderer everything an item needs, and say which texture belongs to which layer.
    pub fn dress(&mut self, r: &mut Renderer, item: &Item, dye: &Dye) -> Result<HashMap<String, u64>, String> {
        let mut keys = HashMap::new();
        let ground = item.ground(dye);
        for l in item.layers.iter().filter(|l| !l.hidden) {
            let art = self.get(&l.file)?;
            let key = art.key(l, ground);
            if !r.has_art(key) {
                r.set_art(key, &art.texture(l, ground));
            }
            keys.insert(id(l), key);
        }
        Ok(keys)
    }
}

/// A layer by what decides its looks, so that moving it does not lose its picture.
pub fn id(l: &Layer) -> String {
    format!("{}|{}|{:?}|{:?}|{}", l.file, l.area, l.method, l.prep, l.flip)
}
