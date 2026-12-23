//! What can be printed, where, and at what real size. All lengths are centimetres.

use crate::mesh::Mesh;
use crate::own::Own;
use glam::{Vec2, vec2};
use std::sync::{Arc, OnceLock};

pub const INCH: f32 = 2.54;

/// How ink gets onto the product. It changes how the mockup looks and what can go wrong.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Method {
    /// Direct to garment: ink soaks into the knit.
    Dtg,
    /// Direct to film: a thin transfer that sits on top.
    Dtf,
    Screen,
    Embroidery,
    /// The cloth is printed before it is sewn, garment colour and all, so nothing has to fit in a box.
    AllOver,
    /// Dye or UV ink on a smooth blank: mugs, paper, vinyl.
    Print,
}

/// What a method can physically hold.
pub struct Limits {
    /// Thinnest line that survives, cm.
    pub line: f32,
    /// Whether see-through pixels print as see-through ink.
    pub translucent: bool,
    pub max_colors: Option<usize>,
}

impl Method {
    pub fn name(self) -> &'static str {
        match self {
            Method::Dtg => "DTG",
            Method::Dtf => "DTF",
            Method::Screen => "Screen print",
            Method::Embroidery => "Embroidery",
            Method::AllOver => "All-over",
            Method::Print => "Full colour",
        }
    }

    pub fn about(self) -> &'static str {
        match self {
            Method::Dtg => "Inkjet straight into the cotton. Soft, any number of colours.",
            Method::Dtf => "A printed film, heat-pressed on. Crisp and bright on any fabric.",
            Method::Screen => "One stencil per ink. Best value for a run of one design.",
            Method::Embroidery => "Stitched thread. Bold shapes only.",
            Method::AllOver => {
                "Printed on white cloth before sewing, garment colour included. Runs over every seam; keep words away from them."
            }
            Method::Print => "Full-colour print on a smooth surface.",
        }
    }

    pub fn limits(self) -> Limits {
        match self {
            Method::Dtg => Limits { line: 0.035, translucent: false, max_colors: None },
            Method::Dtf => Limits { line: 0.05, translucent: false, max_colors: None },
            Method::Screen => Limits { line: 0.035, translucent: false, max_colors: Some(6) },
            Method::Embroidery => Limits { line: 0.12, translucent: false, max_colors: Some(15) },
            Method::AllOver => Limits { line: 0.05, translucent: true, max_colors: None },
            Method::Print => Limits { line: 0.02, translucent: true, max_colors: None },
        }
    }
}

/// A place a printer can reach.
#[derive(Debug)]
pub struct Area {
    pub name: &'static str,
    pub panel: &'static str,
    /// Top centre of the printable rectangle, on the pattern piece.
    pub top: Vec2,
    /// Printable width and height. The first is standard; others are offered by some printers.
    pub sizes: &'static [[f32; 2]],
    /// Printed on the inside of the cloth (neck labels).
    pub inside: bool,
    /// Turntable angle that shows this area, radians.
    pub yaw: f32,
    pub pitch: f32,
    /// How far the surface is from lying flat, as a share of any length on it. Garments are cut flat.
    pub stretch: f32,
    /// The share of the area that is on the product.
    pub cover: f32,
}

impl Area {
    pub fn size(&self, large: bool) -> Vec2 {
        Vec2::from(self.sizes[if large { self.sizes.len() - 1 } else { 0 }])
    }

    /// Bottom-left and top-right corners on the pattern piece, for a garment graded by `scale`.
    /// The place moves with the garment size; the printable rectangle does not grow.
    pub fn rect(&self, scale: Vec2, large: bool) -> (Vec2, Vec2) {
        let (s, top) = (self.size(large), self.top * scale);
        (top - vec2(s.x / 2.0, s.y), top + vec2(s.x / 2.0, 0.0))
    }
}

/// Flat half-chest and body length, cm.
#[derive(Debug)]
pub struct Size {
    pub name: &'static str,
    pub width: f32,
    pub length: f32,
}

#[derive(Debug)]
pub struct Swatch {
    pub name: &'static str,
    pub rgb: [u8; 3],
    pub heather: bool,
}

/// Where a product's mesh comes from.
#[derive(Debug)]
pub enum Shape {
    /// Built into the app.
    Shipped(&'static [u8]),
    /// Added by whoever made the project.
    Own(&'static Own),
}

#[derive(Debug)]
pub struct Product {
    pub id: &'static str,
    pub name: &'static str,
    pub blank: &'static str,
    pub shape: Shape,
    pub areas: &'static [Area],
    pub sizes: &'static [Size],
    /// The size the pattern was cut in.
    pub base: usize,
    pub colors: &'static [Swatch],
    pub methods: &'static [Method],
    /// Panels that take the product colour; the rest keep `fixed`.
    pub dyed: &'static [&'static str],
    pub fixed: [u8; 3],
}

const fn inches(w: f32, h: f32) -> [f32; 2] {
    [w * INCH, h * INCH]
}

const fn size(name: &'static str, w: f32, l: f32) -> Size {
    Size { name, width: w * INCH, length: l * INCH }
}

const fn dye(name: &'static str, rgb: u32) -> Swatch {
    Swatch { name, rgb: [(rgb >> 16) as u8, (rgb >> 8) as u8, rgb as u8], heather: false }
}

const fn heather(name: &'static str, rgb: u32) -> Swatch {
    Swatch { heather: true, ..dye(name, rgb) }
}

/// Unisex tee chart (as Bella+Canvas 3001): flat width × body length, inches.
const TEE_SIZES: &[Size] = &[
    size("XS", 16.5, 27.0),
    size("S", 18.0, 28.0),
    size("M", 20.0, 29.0),
    size("L", 22.0, 30.0),
    size("XL", 24.0, 31.0),
    size("2XL", 26.0, 32.0),
    size("3XL", 28.0, 33.0),
];

const FLEECE_SIZES: &[Size] = &[
    size("S", 20.0, 27.0),
    size("M", 22.0, 28.0),
    size("L", 24.0, 29.0),
    size("XL", 26.0, 30.0),
    size("2XL", 28.0, 31.0),
    size("3XL", 30.0, 32.0),
];

const ONE_SIZE: &[Size] = &[Size { name: "One size", width: 1.0, length: 1.0 }];

pub const COTTON: &[Swatch] = &[
    dye("White", 0xF6F6F3),
    dye("Natural", 0xEBE3D1),
    dye("Black", 0x1A1A1C),
    heather("Athletic Grey", 0xB9BABB),
    heather("Charcoal", 0x4A4B4F),
    dye("Navy", 0x1C2437),
    dye("Royal", 0x2349A0),
    dye("Sky", 0xA9CBE3),
    heather("Slate Blue", 0x5C6F86),
    dye("Forest", 0x1D3B2C),
    dye("Olive", 0x5A5A3C),
    dye("Sage", 0xA3AE95),
    dye("Kelly", 0x1C7F4B),
    dye("Red", 0xB61F2B),
    dye("Maroon", 0x4F1A26),
    dye("Burnt Orange", 0xBE5A2A),
    dye("Gold", 0xE6A92E),
    dye("Sand", 0xCDB997),
    dye("Brown", 0x4A3428),
    dye("Pink", 0xEFBECB),
    heather("Mauve", 0xA5737F),
    dye("Lavender", 0xB9ABD6),
];

const CANVAS: &[Swatch] = &[
    dye("Natural", 0xE7DCC4),
    dye("Black", 0x1C1B1C),
    dye("Navy", 0x1F2940),
    dye("Red", 0xA6222C),
    dye("Forest", 0x234232),
];

const CAP: &[Swatch] = &[
    dye("Black", 0x1A1A1C),
    dye("White", 0xF1F0EC),
    dye("Navy", 0x1C2437),
    dye("Stone", 0xCBBFA6),
    dye("Olive", 0x55573A),
    dye("Red", 0xAE1F2A),
    dye("Forest", 0x1D3B2C),
    dye("Grey", 0x8A8C8E),
];

pub const CERAMIC: &[Swatch] = &[
    dye("White", 0xF8F8F6),
    dye("Black", 0x161617),
    dye("Cream", 0xEFE6D2),
    dye("Cobalt", 0x1F3C88),
    dye("Sage", 0x9DAA91),
    dye("Coral", 0xE0705C),
];

const FRAMES: &[Swatch] =
    &[dye("Black", 0x1A1918), dye("White", 0xF2F1ED), dye("Oak", 0xB88A58), dye("Walnut", 0x5B3B28)];

const VINYL: &[Swatch] = &[dye("White edge", 0xFAFAF8), dye("Black edge", 0x161617), dye("Holo grey", 0xC9CCD6)];

pub const CLOTH: &[Method] = &[Method::Dtg, Method::Dtf, Method::Screen, Method::Embroidery, Method::AllOver];
const FULL: &[[f32; 2]] = &[inches(12.0, 16.0), inches(15.0, 18.0)];
const SLEEVE: &[[f32; 2]] = &[inches(3.5, 3.5)];
const LONG_SLEEVE: &[[f32; 2]] = &[inches(3.0, 14.0)];
const LABEL: &[[f32; 2]] = &[inches(3.0, 3.0)];

const fn area(name: &'static str, panel: &'static str, top: Vec2, sizes: &'static [[f32; 2]], yaw: f32) -> Area {
    Area { name, panel, top, sizes, inside: false, yaw, pitch: 0.04, stretch: 0.0, cover: 1.0 }
}

const PI: f32 = std::f32::consts::PI;

macro_rules! mesh {
    ($name:literal) => {
        Shape::Shipped(include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/garments/", $name, ".mesh")))
    };
}

pub static PRODUCTS: &[Product] = &[
    Product {
        id: "tee",
        name: "T-shirt",
        blank: "Unisex cotton tee",
        shape: mesh!("tee"),
        areas: &[
            area("Front", "front", vec2(0.0, 58.5), FULL, 0.0),
            area("Back", "back", vec2(0.0, 65.0), FULL, PI),
            area("Left sleeve", "left sleeve", vec2(0.0, 12.0), SLEEVE, -1.25),
            area("Right sleeve", "right sleeve", vec2(0.0, 12.0), SLEEVE, 1.25),
            Area { inside: true, pitch: 0.5, ..area("Neck label", "back", vec2(0.0, 71.6), LABEL, 0.0) },
        ],
        sizes: TEE_SIZES,
        base: 3,
        colors: COTTON,
        methods: CLOTH,
        dyed: &[],
        fixed: [255; 3],
    },
    Product {
        id: "long",
        name: "Long sleeve",
        blank: "Unisex long-sleeve tee",
        shape: mesh!("long"),
        areas: &[
            area("Front", "front", vec2(0.0, 58.5), FULL, 0.0),
            area("Back", "back", vec2(0.0, 65.0), FULL, PI),
            area("Left sleeve", "left sleeve", vec2(0.0, 45.0), LONG_SLEEVE, -1.25),
            area("Right sleeve", "right sleeve", vec2(0.0, 45.0), LONG_SLEEVE, 1.25),
            Area { inside: true, pitch: 0.5, ..area("Neck label", "back", vec2(0.0, 71.6), LABEL, 0.0) },
        ],
        sizes: TEE_SIZES,
        base: 3,
        colors: COTTON,
        methods: CLOTH,
        dyed: &[],
        fixed: [255; 3],
    },
    Product {
        id: "crew",
        name: "Sweatshirt",
        blank: "Heavy-blend crewneck",
        shape: mesh!("crew"),
        areas: &[
            area("Front", "front", vec2(0.0, 50.0), FULL, 0.0),
            area("Back", "back", vec2(0.0, 56.0), FULL, PI),
            area("Left sleeve", "left sleeve", vec2(0.0, 40.0), LONG_SLEEVE, -1.25),
            area("Right sleeve", "right sleeve", vec2(0.0, 40.0), LONG_SLEEVE, 1.25),
        ],
        sizes: FLEECE_SIZES,
        base: 2,
        colors: COTTON,
        methods: CLOTH,
        dyed: &[],
        fixed: [255; 3],
    },
    Product {
        id: "hoodie",
        name: "Hoodie",
        blank: "Heavy-blend pullover",
        shape: mesh!("hoodie"),
        areas: &[
            // The pocket starts 20.5 cm up, so a front print stops above it.
            area("Front", "front", vec2(0.0, 51.0), &[inches(12.0, 11.5)], 0.0),
            area("Back", "back", vec2(0.0, 55.0), FULL, PI),
            area("Pocket", "pocket", vec2(0.0, 18.0), &[inches(8.0, 5.0)], 0.0),
            area("Left sleeve", "left sleeve", vec2(0.0, 40.0), LONG_SLEEVE, -1.25),
            area("Right sleeve", "right sleeve", vec2(0.0, 40.0), LONG_SLEEVE, 1.25),
        ],
        sizes: FLEECE_SIZES,
        base: 2,
        colors: COTTON,
        methods: CLOTH,
        dyed: &[],
        fixed: [255; 3],
    },
    Product {
        id: "tote",
        name: "Tote bag",
        blank: "12 oz canvas tote",
        shape: mesh!("tote"),
        areas: &[
            area("Front", "front", vec2(0.0, 36.0), &[inches(11.0, 12.0)], 0.0),
            area("Back", "back", vec2(0.0, 36.0), &[inches(11.0, 12.0)], PI),
        ],
        sizes: ONE_SIZE,
        base: 0,
        colors: CANVAS,
        methods: &[Method::Dtf, Method::Screen, Method::Dtg, Method::Embroidery, Method::AllOver],
        dyed: &[],
        fixed: [255; 3],
    },
    Product {
        id: "cap",
        name: "Cap",
        blank: "Structured six-panel",
        shape: mesh!("cap"),
        areas: &[Area { pitch: 0.12, ..area("Front", "front", vec2(0.0, 8.0), &[inches(4.8, 2.4)], 0.0) }],
        sizes: ONE_SIZE,
        base: 0,
        colors: CAP,
        methods: &[Method::Embroidery, Method::Dtf],
        dyed: &[],
        fixed: [255; 3],
    },
    Product {
        id: "mug",
        name: "Mug",
        blank: "11 oz ceramic",
        shape: mesh!("mug"),
        areas: &[Area { pitch: 0.16, ..area("Wrap", "wrap", vec2(0.0, 8.9), &[[21.0, 8.2]], 0.45) }],
        sizes: ONE_SIZE,
        base: 0,
        colors: CERAMIC,
        methods: &[Method::Print],
        dyed: &[],
        fixed: [255; 3],
    },
    Product {
        id: "poster",
        name: "Poster",
        blank: "18 × 24 in, framed",
        shape: mesh!("poster"),
        areas: &[area("Print", "print", vec2(0.0, 12.0 * INCH), &[inches(18.0, 24.0)], 0.0)],
        sizes: ONE_SIZE,
        base: 0,
        colors: FRAMES,
        methods: &[Method::Print],
        dyed: &["frame"],
        fixed: [250, 249, 246],
    },
    Product {
        id: "sticker",
        name: "Sticker",
        blank: "Die-cut vinyl",
        shape: mesh!("sticker"),
        areas: &[area("Sticker", "sticker", vec2(0.0, 6.0), &[[12.0, 12.0]], 0.0)],
        sizes: ONE_SIZE,
        base: 0,
        colors: VINYL,
        methods: &[Method::Print],
        dyed: &[],
        fixed: [255; 3],
    },
];

pub fn find(id: &str) -> Option<&'static Product> {
    PRODUCTS.iter().find(|p| p.id == id)
}

impl Product {
    /// Unpacked on first use, then kept.
    pub fn mesh(&self) -> Arc<Mesh> {
        static OPEN: [OnceLock<Arc<Mesh>>; 16] = [const { OnceLock::new() }; 16];
        let bytes = match self.shape {
            Shape::Own(own) => return own.mesh(),
            Shape::Shipped(bytes) => bytes,
        };
        let i = PRODUCTS.iter().position(|p| p.id == self.id).expect("products live in the catalogue");
        let open = || Mesh::from_bytes(bytes).expect("embedded meshes are checked by a test").into();
        OPEN[i].get_or_init(open).clone()
    }

    pub fn area(&self, name: &str) -> Option<&'static Area> {
        self.areas.iter().find(|a| a.name == name)
    }

    pub fn size_index(&self, name: &str) -> usize {
        self.sizes.iter().position(|s| s.name == name).unwrap_or(self.base)
    }

    /// The colour of a panel that does not come in the product's.
    pub fn tint(&self, panel: &str) -> Option<[u8; 3]> {
        match self.shape {
            Shape::Own(own) => own.tint(panel),
            Shape::Shipped(_) => (!self.dyed.is_empty() && !self.dyed.contains(&panel)).then_some(self.fixed),
        }
    }

    /// Width and height of a size relative to the size the pattern was cut in.
    pub fn scale(&self, size: usize) -> Vec2 {
        let (s, b) = (&self.sizes[size.min(self.sizes.len() - 1)], &self.sizes[self.base]);
        vec2(s.width / b.width, s.length / b.length)
    }

    pub fn is_cloth(&self) -> bool {
        self.methods[0] != Method::Print
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_print_area_lies_on_its_panel() {
        for p in PRODUCTS {
            let mesh = p.mesh();
            for a in p.areas {
                let panel = mesh.panel(a.panel).unwrap_or_else(|| panic!("{} has no panel {}", p.id, a.panel));
                let (lo, hi) = a.rect(Vec2::ONE, false);
                assert!(
                    lo.cmpge(panel.uv_min - 0.1).all() && hi.cmple(panel.uv_max + 0.1).all(),
                    "{} {}: {lo}..{hi} is off the cloth {}..{}",
                    p.id,
                    a.name,
                    panel.uv_min,
                    panel.uv_max
                );
            }
            for d in p.dyed {
                assert!(mesh.panel(d).is_some());
            }
        }
    }

    #[test]
    fn the_cut_size_is_not_rescaled() {
        for p in PRODUCTS {
            assert_eq!(p.scale(p.base), Vec2::ONE, "{}", p.id);
        }
        let tee = find("tee").unwrap();
        assert!(tee.scale(tee.size_index("3XL")).x > 1.2);
        assert_eq!(tee.size_index("no such size"), tee.base);
    }

    /// A sleeve caught on itself while draping shows up as badly stretched triangles.
    #[test]
    fn no_cloth_is_tangled() {
        for p in PRODUCTS.iter().filter(|p| p.is_cloth() && p.id != "cap") {
            let mesh = p.mesh();
            let mut bad = 0;
            for t in mesh.indices.chunks_exact(3) {
                let v = [0, 1, 2].map(|i| mesh.vertices[t[i] as usize]);
                let flat = (v[1].uv - v[0].uv).perp_dot(v[2].uv - v[0].uv).abs();
                let draped = (v[1].pos - v[0].pos).cross(v[2].pos - v[0].pos).length();
                bad += usize::from(flat > 0.2 && draped > flat * 1.8);
            }
            assert!(bad < 12, "{}: {bad} badly stretched triangles", p.id);
        }
    }

    /// The whole promise: a centimetre on the pattern is a centimetre of draped cloth.
    #[test]
    fn prints_keep_their_real_size_on_the_cloth() {
        for p in PRODUCTS {
            let mesh = p.mesh();
            for a in p.areas {
                let panel = mesh.panel(a.panel).unwrap();
                let (lo, hi) = a.rect(Vec2::ONE, false);
                let (mut flat, mut draped) = (0.0, 0.0);
                for t in mesh.indices[panel.indices.start as usize..panel.indices.end as usize].chunks_exact(3) {
                    let v = [0, 1, 2].map(|i| mesh.vertices[t[i] as usize]);
                    if v.iter().all(|v| v.uv.cmpge(lo).all() && v.uv.cmple(hi).all()) {
                        flat += (v[1].uv - v[0].uv).perp_dot(v[2].uv - v[0].uv).abs();
                        draped += (v[1].pos - v[0].pos).cross(v[2].pos - v[0].pos).length();
                    }
                }
                let ratio = (draped / flat).sqrt();
                assert!((0.95..1.05).contains(&ratio), "{} {}: prints at {ratio:.3} of true size", p.id, a.name);
            }
        }
    }
}
