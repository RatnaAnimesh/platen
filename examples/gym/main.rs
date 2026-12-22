//! A fitting room without a window, for teaching a machine to sew.
//!
//! It reads orders from its input and answers on its output, both as little-endian numbers, until the input ends.
//! An order is how many garments (u32), then for each a style (f32) and [`MEASURES`] measurements (f32, cm). The
//! answer has for each garment: whether it could be sewn (f32), its mean stretch (f32), and [`VIEWS`] pictures of
//! [`SIZE`]² distances from the camera (f32, m), 0 where there is no cloth. `--styles` lists the styles instead, and
//! `--make NAME STYLE CM…` writes one garment as `NAME.json`, which Platen's Pattern tab opens, and `NAME.png`.

use glam::Vec3;
use platen::sew::bake;
use platen::sew::blocks::{STYLES, to_measure};
use platen::sew::body::{Body, Still};
use platen::sew::cloth::{Cloth, Fall};
use std::io::{Read, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

const MEASURES: usize = 12;
const VIEWS: usize = 3;
const SIZE: usize = 128;
/// How wide a picture is and the height of its middle, cm. A person fits, arms and all.
const WIDE: f32 = 192.0;
const MIDDLE: f32 = -52.0;
/// The camera is this far from the middle of the body, cm.
const FAR: f32 = 250.0;
/// Without it most trousers slide off.
const GRIP: f32 = 1.0;

/// Seen from the front, the back and the wearer's left, each point as far away as it is. No perspective.
fn look(c: &Cloth) -> Vec<f32> {
    let mut out = vec![0.0; VIEWS * SIZE * SIZE];
    let turns: [fn(Vec3) -> Vec3; VIEWS] = [|p| p, |p| Vec3::new(-p.x, p.y, -p.z), |p| Vec3::new(-p.z, p.y, p.x)];
    let scale = SIZE as f32 / WIDE;
    for (view, turn) in out.chunks_exact_mut(SIZE * SIZE).zip(turns) {
        for t in &c.tris {
            let p = t.map(|i| {
                let q = turn(c.pos[c.particle[i]]);
                Vec3::new((q.x + WIDE / 2.0) * scale, (MIDDLE + WIDE / 2.0 - q.y) * scale, (FAR - q.z) / 100.0)
            });
            let area = (p[1] - p[0]).truncate().perp_dot((p[2] - p[0]).truncate());
            if area.abs() < 1e-6 {
                continue;
            }
            let (lo, hi) = (p[0].min(p[1]).min(p[2]), p[0].max(p[1]).max(p[2]));
            let last = SIZE as f32 - 1.0;
            for y in lo.y.clamp(0.0, last) as usize..=hi.y.clamp(0.0, last) as usize {
                for x in lo.x.clamp(0.0, last) as usize..=hi.x.clamp(0.0, last) as usize {
                    let q = glam::vec2(x as f32 + 0.5, y as f32 + 0.5);
                    let w = [(1, 2), (2, 0), (0, 1)]
                        .map(|(a, b)| (p[a].truncate() - q).perp_dot(p[b].truncate() - q) / area);
                    if w.iter().all(|w| *w >= 0.0) {
                        let z = p[0].z * w[0] + p[1].z * w[1] + p[2].z * w[2];
                        let at = &mut view[y * SIZE + x];
                        if *at == 0.0 || z < *at {
                            *at = z;
                        }
                    }
                }
            }
        }
    }
    out
}

/// Bodies that were measured before.
type Wardrobe = Mutex<Vec<(Body, Arc<Still>)>>;

fn still(all: &Wardrobe, body: &Body) -> Arc<Still> {
    let mut all = all.lock().expect("nobody panics in here");
    if let Some((_, s)) = all.iter().find(|(b, _)| b == body) {
        return s.clone();
    }
    let s = Arc::new(Still::new(&body.figure()));
    all.push((*body, s.clone()));
    s
}

fn sewn(order: &[f32], spacing: f32, bodies: &Wardrobe) -> Option<(f32, Vec<f32>)> {
    let d = to_measure(order[0] as usize, &order[1..])?;
    let mut c = Cloth::sew(&mut d.cut(), spacing).ok()?;
    d.hold(&mut c);
    c.still_body = Some(still(bodies, &d.body.rest()));
    c.grip = GRIP;
    // Shorter than the app takes: it only has to hang, not to come to rest.
    let body = d.body.rest();
    for (how, seconds) in [(Fall::GATHER, 0.6), (Fall::DROP, 1.2), (Fall::SETTLE, 0.4)] {
        c.fall(&body, how, seconds);
    }
    c.pos.iter().all(|p| p.is_finite()).then(|| (c.strain().0, look(&c)))
}

/// Sewn as finely as the app finishes a garment, and drawn from three sides.
fn make(name: &str, order: &[f32]) -> Result<(), String> {
    let d = to_measure(order[0] as usize, &order[1..]).ok_or("there is no such garment")?;
    d.save(std::path::Path::new(&format!("{name}.json")))?;
    let mut g = d.cut();
    let mut coarse = Cloth::sew(&mut d.cut(), 2.0)?;
    let mut c = Cloth::sew(&mut g, 1.05)?;
    let body = Arc::new(Still::new(&d.body.rest().figure()));
    for c in [&mut coarse, &mut c] {
        d.hold(c);
        (c.still_body, c.grip) = (Some(body.clone()), GRIP);
    }
    coarse.drape(&d.body);
    c.follow(&coarse, Some);
    c.fall(&d.body, Fall::DROP, 0.8);
    c.fall(&d.body, Fall::SETTLE, 0.8);
    c.smooth(2);
    let hems: Vec<f32> = d.pieces.iter().map(|p| d.fabrics[p.fabric].hem()).collect();
    let mesh = bake::mesh(&g, &c, &hems, None);
    let mut sheet = image::RgbImage::new(1500, 500);
    for (i, yaw) in [0.0, 0.9, std::f32::consts::PI].into_iter().enumerate() {
        image::imageops::replace(&mut sheet, &bake::preview(&mesh, yaw, 500), i as i64 * 500, 0);
    }
    sheet.save(format!("{name}.png")).map_err(|e| e.to_string())
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--styles") {
        for s in STYLES {
            let all: Vec<String> = s.measures.iter().map(|(n, lo, hi)| format!("{n}:{lo}:{hi}")).collect();
            println!("{}|{}", s.name, all.join("|"));
        }
        return;
    }
    if let [flag, name, order @ ..] = &args[..]
        && flag == "--make"
    {
        make(name, &order.iter().map(|a| a.parse().expect("a number")).collect::<Vec<f32>>()).expect("it can be made");
        return;
    }
    let spacing = args.first().and_then(|a| a.parse().ok()).unwrap_or(4.0);
    let bodies = Wardrobe::default();
    let cores = std::thread::available_parallelism().map_or(4, usize::from);
    let alone = || rayon::ThreadPoolBuilder::new().num_threads(1).build().expect("a thread can be started");
    let pools: Vec<_> = (0..cores).map(|_| alone()).collect();
    let (mut from, mut to) = (std::io::stdin().lock(), std::io::stdout().lock());
    let mut count = [0; 4];
    while from.read_exact(&mut count).is_ok() {
        let mut raw = vec![0; u32::from_le_bytes(count) as usize * (1 + MEASURES) * 4];
        from.read_exact(&mut raw).expect("the order is cut short");
        let orders: Vec<f32> = raw.chunks_exact(4).map(|b| f32::from_le_bytes([b[0], b[1], b[2], b[3]])).collect();
        let all: Vec<&[f32]> = orders.chunks_exact(1 + MEASURES).collect();
        let (next, done) = (AtomicUsize::new(0), Mutex::new(vec![vec![]; all.len()]));
        // A garment to a core. Sharing one garment out costs more than it saves at this size.
        std::thread::scope(|s| {
            for pool in &pools {
                s.spawn(|| {
                    loop {
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        let Some(o) = all.get(i) else { break };
                        let work = || pool.install(|| sewn(o, spacing, &bodies));
                        let made = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)).ok().flatten();
                        let ok = f32::from(u8::from(made.is_some()));
                        let (strain, seen) = made.unwrap_or((0.0, vec![0.0; VIEWS * SIZE * SIZE]));
                        done.lock().expect("nobody panics in here")[i] = [vec![ok, strain], seen].concat();
                    }
                });
            }
        });
        let done = done.into_inner().expect("nobody panics in here");
        let bytes: Vec<u8> = done.iter().flatten().flat_map(|v| v.to_le_bytes()).collect();
        to.write_all(&bytes).and_then(|()| to.flush()).expect("nobody listens any more");
    }
}
