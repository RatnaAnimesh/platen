//! What a picture looks like, in numbers that other pictures can be compared with.
//!
//! The eye is the seeing half of [Marqo-FashionSigLIP](https://huggingface.co/Marqo/marqo-fashionSigLIP) (Apache 2.0), a
//! vision transformer trained on fashion. `training/shrink.py` packs it into a seventh of its size, and Platen fetches
//! that once, when somebody first shows it pictures. It runs here, on the processor, so no picture leaves the computer.

use crate::update;
use rayon::prelude::*;
use std::io::Read;
use std::path::{Path, PathBuf};

/// A picture is this many pixels wide and high to the eye.
pub const SIDE: usize = 224;
/// How many numbers say what one looks like.
pub const WIDE: usize = 768;
const PATCH: usize = 16;
const TOKENS: usize = (SIDE / PATCH) * (SIDE / PATCH);
const HEADS: usize = 12;
const HEAD: usize = WIDE / HEADS;
const DEEP: usize = 12;
const HIDDEN: usize = 4 * WIDE;
/// Pictures looked at together. More would only take more memory.
const TOGETHER: usize = 8;

pub type Look = [f32; WIDE];

/// Numbers as whole steps of one size.
struct Packed {
    step: f32,
    rows: usize,
    data: Whole,
}

enum Whole {
    /// The large ones. They are unpacked only while they are needed, or they would take 370 MB.
    Fine(Vec<i8>),
    Exact(Vec<f32>),
}

impl Packed {
    fn open(&self, to: &mut Vec<f32>) {
        to.clear();
        match &self.data {
            Whole::Fine(d) => to.extend(d.iter().map(|v| f32::from(*v) * self.step)),
            Whole::Exact(d) => to.extend_from_slice(d),
        }
    }

    fn exact(&self) -> &[f32] {
        match &self.data {
            Whole::Exact(d) => d,
            Whole::Fine(_) => unreachable!("checked when the file was read"),
        }
    }
}

/// A matrix and what is added to its answers.
struct Linear {
    by: Packed,
    add: Packed,
}

struct Norm(Packed, Packed);

struct Block {
    norm: Norm,
    qkv: Linear,
    proj: Linear,
    dense: Dense,
}

/// What follows attention: a norm and two matrices, added to what went in.
struct Dense {
    norm: Norm,
    up: Linear,
    down: Linear,
}

pub struct Eye {
    patch: Linear,
    place: Packed,
    blocks: Vec<Block>,
    norm: Norm,
    ask: Packed,
    q: Linear,
    kv: Linear,
    proj: Linear,
    dense: Dense,
}

/// The parts of a file, one after another.
pub(crate) struct Parts<R>(std::io::BufReader<flate2::read::ZlibDecoder<R>>);

impl<R: Read> Parts<R> {
    pub fn new(file: R) -> Self {
        Self(std::io::BufReader::with_capacity(1 << 20, flate2::read::ZlibDecoder::new(file)))
    }

    /// The next one, as plain numbers, if it is as large as it should be.
    pub fn numbers(&mut self, rows: usize, columns: usize, fine: bool) -> std::io::Result<Vec<f32>> {
        let mut out = vec![];
        self.next(rows, columns, fine)?.open(&mut out);
        Ok(out)
    }

    fn next(&mut self, rows: usize, columns: usize, fine: bool) -> std::io::Result<Packed> {
        let bad = || std::io::Error::other("this is not the file it should be");
        let mut head = [0; 16];
        self.0.read_exact(&mut head)?;
        let word = |i: usize| <[u8; 4]>::try_from(&head[i * 4..i * 4 + 4]).expect("four of them");
        let [bytes, r, c] = [0, 1, 2].map(|i| u32::from_le_bytes(word(i)) as usize);
        let step = f32::from_le_bytes(word(3));
        if [bytes, r, c] != [if fine { 1 } else { 2 }, rows, columns] {
            return Err(bad());
        }
        let mut raw = vec![0_u8; bytes * r * c];
        self.0.read_exact(&mut raw)?;
        let data = if fine {
            Whole::Fine(bytemuck::allocation::cast_vec(raw))
        } else {
            let exact = |b: &[u8]| f32::from(i16::from_le_bytes([b[0], b[1]])) * step;
            Whole::Exact(raw.chunks_exact(2).map(exact).collect())
        };
        Ok(Packed { step, rows, data })
    }

    fn linear(&mut self, to: usize, from: usize) -> std::io::Result<Linear> {
        Ok(Linear { by: self.next(to, from, true)?, add: self.next(1, to, false)? })
    }

    fn norm(&mut self) -> std::io::Result<Norm> {
        Ok(Norm(self.next(1, WIDE, false)?, self.next(1, WIDE, false)?))
    }

    fn dense(&mut self) -> std::io::Result<Dense> {
        Ok(Dense { norm: self.norm()?, up: self.linear(HIDDEN, WIDE)?, down: self.linear(WIDE, HIDDEN)? })
    }
}

/// A matrix that lies in memory with `next` numbers from one row to the one below.
#[derive(Clone, Copy)]
struct Matrix<'a> {
    at: &'a [f32],
    next: usize,
    turned: bool,
}

impl<'a> Matrix<'a> {
    fn new(at: &'a [f32], next: usize) -> Self {
        Self { at, next, turned: false }
    }

    fn turn(self) -> Self {
        Self { turned: !self.turned, ..self }
    }

    /// Whether `rows` by `columns` of it are really there.
    fn holds(self, rows: usize, columns: usize) -> bool {
        let (r, c) = if self.turned { (columns, rows) } else { (rows, columns) };
        c <= self.next && (r - 1) * self.next + c <= self.at.len()
    }
}

/// `out` = `a` × `b`, which are `m` × `k` and `k` × `n`.
fn multiply([m, k, n]: [usize; 3], a: Matrix, b: Matrix, out: &mut [f32], next: usize) {
    assert!(a.holds(m, k) && b.holds(k, n) && Matrix::new(out, next).holds(m, n));
    // Every Mac has units for exactly this, which only Apple's own library may use.
    #[cfg(target_os = "macos")]
    {
        #[link(name = "Accelerate", kind = "framework")]
        unsafe extern "C" {
            #[rustfmt::skip]
            fn cblas_sgemm(
                order: i32,
                turn_a: i32,
                turn_b: i32,
                m: i32,
                n: i32,
                k: i32,
                alpha: f32,
                a: *const f32,
                lda: i32,
                b: *const f32,
                ldb: i32,
                beta: f32,
                c: *mut f32,
                ldc: i32,
            );
        }
        let turn = |x: Matrix| if x.turned { 112 } else { 111 };
        let [mi, ki, ni, la, lb, lc] = [m, k, n, a.next, b.next, next].map(|v| v as i32);
        // SAFETY: all three matrices lie within their slices, as checked above; 101 is for row after row.
        unsafe {
            cblas_sgemm(
                101,
                turn(a),
                turn(b),
                mi,
                ni,
                ki,
                1.0,
                a.at.as_ptr(),
                la,
                b.at.as_ptr(),
                lb,
                0.0,
                out.as_mut_ptr(),
                lc,
            );
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let steps = |x: Matrix| if x.turned { (1, x.next as isize) } else { (x.next as isize, 1) };
        let ((ra, ca), (rb, cb)) = (steps(a), steps(b));
        // SAFETY: all three matrices lie within their slices, as checked above.
        unsafe {
            matrixmultiply::sgemm(
                m,
                k,
                n,
                1.0,
                a.at.as_ptr(),
                ra,
                ca,
                b.at.as_ptr(),
                rb,
                cb,
                0.0,
                out.as_mut_ptr(),
                next as isize,
                1,
            );
        }
    }
}

/// e to the power of `x`, written so that the compiler does many at once.
#[inline(always)]
fn exp(x: f32) -> f32 {
    const ROUND: f32 = 12_582_912.0; // adding it leaves no room for anything after the point
    let x = x.clamp(-87.0, 88.0);
    let n = (x * std::f32::consts::LOG2_E + ROUND) - ROUND;
    let r = x - n * 0.693_359_4 + n * 2.121_944_4e-4;
    let p = 1.0 + r * (1.0 + r * (0.5 + r * (0.166_666_6 + r * (0.041_665_8 + r * (0.008_333_6 + r * 0.001_393)))));
    p * f32::from_bits(((n as i32 + 127) << 23) as u32)
}

/// x times how much of a bell curve is below x (Abramowitz and Stegun 7.1.26).
#[inline(always)]
fn gelu(x: f32) -> f32 {
    let z = x.abs() * std::f32::consts::FRAC_1_SQRT_2;
    let t = 1.0 / (1.0 + 0.327_591_1 * z);
    let p = t * (0.254_829_6 + t * (-0.284_496_74 + t * (1.421_413_7 + t * (-1.453_152 + t * 1.061_405_4))));
    let tail = 0.5 * p * exp(-z * z);
    x * if x < 0.0 { tail } else { 1.0 - tail }
}

/// All of them brought together, sixteen at a time. Added up one after another, each would wait for the one before.
#[inline(always)]
fn fold(x: &[f32], from: f32, f: impl Fn(f32, f32) -> f32, join: impl Fn(f32, f32) -> f32) -> f32 {
    let mut lanes = [from; 16];
    let (many, rest) = x.as_chunks::<16>();
    for c in many {
        for i in 0..16 {
            lanes[i] = f(lanes[i], c[i]);
        }
    }
    let rest = rest.iter().fold(from, |a, v| f(a, *v));
    lanes.into_iter().fold(rest, join)
}

fn softmax(row: &mut [f32]) {
    let more = |a: f32, b: f32| if b > a { b } else { a };
    let top = fold(row, f32::MIN, more, more);
    row.iter_mut().for_each(|v| *v = exp(*v - top));
    let k = 1.0 / fold(row, 0.0, |a, v| a + v, |a, b| a + b);
    row.iter_mut().for_each(|v| *v *= k);
}

impl Norm {
    fn of(&self, x: &[f32], out: &mut Vec<f32>) {
        let (by, add) = (self.0.exact(), self.1.exact());
        out.clear();
        for row in x.chunks_exact(WIDE) {
            let mean = fold(row, 0.0, |a, v| a + v, |a, b| a + b) / WIDE as f32;
            let spread = fold(row, 0.0, |a, v| a + (v - mean) * (v - mean), |a, b| a + b) / WIDE as f32;
            let k = 1.0 / (spread + 1e-6).sqrt();
            out.extend(row.iter().zip(by).zip(add).map(|((v, b), a)| (v - mean) * k * b + a));
        }
    }
}

/// Matrices unpacked, for all pictures that are looked at together.
type Open = Vec<f32>;

impl Linear {
    /// `x` has one row for each answer.
    fn of(&self, open: &Open, x: &[f32], out: &mut Vec<f32>) {
        let (to, from) = (self.by.rows, open.len() / self.by.rows);
        let rows = x.len() / from;
        out.resize(rows * to, 0.0);
        multiply([rows, from, to], Matrix::new(x, from), Matrix::new(open, from).turn(), out, to);
        for row in out.chunks_exact_mut(to) {
            row.iter_mut().zip(self.add.exact()).for_each(|(v, a)| *v += a);
        }
    }
}

/// Room to work in, kept from one step to the next.
#[derive(Default)]
struct Desk {
    a: Vec<f32>,
    b: Vec<f32>,
    c: Vec<f32>,
}

impl Dense {
    fn add(&self, [up, down]: [&Open; 2], x: &mut [f32], d: &mut Desk) {
        self.norm.of(x, &mut d.a);
        self.up.of(up, &d.a, &mut d.b);
        d.b.iter_mut().for_each(|v| *v = gelu(*v));
        self.down.of(down, &d.b, &mut d.c);
        x.iter_mut().zip(&d.c).for_each(|(x, y)| *x += y);
    }
}

/// Every one of `q` asks all of `k` and takes from `v` what it finds, each head for itself.
fn attend(q: Matrix, k: Matrix, v: Matrix, asking: usize, out: &mut Vec<f32>) {
    let mut odds = vec![0.0; asking * TOKENS];
    out.resize(asking * WIDE, 0.0);
    for h in 0..HEADS {
        let part = |m: Matrix<'_>| m.next;
        let at = h * HEAD;
        let [q, k, v] = [(q, part(q)), (k, part(k)), (v, part(v))].map(|(m, next)| Matrix::new(&m.at[at..], next));
        multiply([asking, HEAD, TOKENS], q, k.turn(), &mut odds, TOKENS);
        let scale = 1.0 / (HEAD as f32).sqrt();
        for row in odds.chunks_exact_mut(TOKENS) {
            row.iter_mut().for_each(|v| *v *= scale);
            softmax(row);
        }
        multiply([asking, TOKENS, HEAD], Matrix::new(&odds, TOKENS), v, &mut out[at..], WIDE);
    }
}

/// Where it is, and what the file was when it was tried with Platen. A better one gets another name.
const FILE: &str = "eye-1.bin";
const SUM: &str = "d4d10318dbd2e40ae9aafd87a8c02fc1a180b12ff4674f42e3a29912b4efb75f";

impl Eye {
    /// The file it is packed in, if it was fetched into `tools` before.
    pub fn find(tools: &Path) -> Option<PathBuf> {
        // Whoever builds Platen has it with the source.
        let source = PathBuf::from(concat!(env!("CARGO_MANIFEST_DIR"), "/assets")).join(FILE);
        let own = update::RELEASED.is_none().then_some(source);
        [Some(tools.join(FILE)), own].into_iter().flatten().find(|p| p.is_file())
    }

    /// Fetch it: 50 MB, once.
    pub fn get(tools: &Path) -> Result<PathBuf, String> {
        Self::get_from(&format!("{}/raw/main/assets", update::SITE), tools)
    }

    fn get_from(site: &str, tools: &Path) -> Result<PathBuf, String> {
        let (to, half) = (tools.join(FILE), tools.join(format!("eye-{}.part", std::process::id())));
        std::fs::create_dir_all(tools).map_err(|e| format!("{}: {e}", tools.display()))?;
        let done = if update::fetch(&format!("{site}/{FILE}"), &half) {
            update::intact(&half, SUM).and_then(|()| std::fs::rename(&half, &to).map_err(|e| e.to_string()))
        } else {
            Err("Check your connection and try again".into())
        };
        let _ = std::fs::remove_file(&half);
        done.map(|()| to).map_err(|e| format!("Could not get what Platen looks at pictures with. {e}"))
    }

    /// Read the file it is packed in.
    pub fn open(path: &Path) -> Result<Self, String> {
        let file = std::fs::File::open(path).map_err(|e| e.to_string())?;
        Self::read(file).map_err(|e| format!("{}: {e}", path.display()))
    }

    fn read(file: impl Read) -> std::io::Result<Self> {
        let mut p = Parts::new(file);
        Ok(Self {
            patch: p.linear(WIDE, 3 * PATCH * PATCH)?,
            place: p.next(TOKENS, WIDE, false)?,
            blocks: (0..DEEP)
                .map(|_| {
                    let (norm, qkv) = (p.norm()?, p.linear(3 * WIDE, WIDE)?);
                    Ok(Block { norm, qkv, proj: p.linear(WIDE, WIDE)?, dense: p.dense()? })
                })
                .collect::<std::io::Result<_>>()?,
            norm: p.norm()?,
            ask: p.next(1, WIDE, false)?,
            q: p.linear(WIDE, WIDE)?,
            kv: p.linear(2 * WIDE, WIDE)?,
            proj: p.linear(WIDE, WIDE)?,
            dense: p.dense()?,
        })
    }

    /// What each picture looks like, as a direction. They are [`SIDE`] by [`SIDE`] pixels of red, green and blue.
    pub fn see(&self, pictures: &[Vec<u8>]) -> Vec<Look> {
        pictures.chunks(TOGETHER).flat_map(|p| self.together(p)).collect()
    }

    fn together(&self, pictures: &[Vec<u8>]) -> Vec<Look> {
        let mut open: [Open; 4] = Default::default();
        self.patch.by.open(&mut open[0]);
        let mut all: Vec<(Vec<f32>, Desk)> = pictures
            .par_iter()
            .map(|p| {
                let mut d = Desk::default();
                self.patch.of(&open[0], &patches(p), &mut d.a);
                let x = d.a.iter().zip(self.place.exact()).map(|(v, at)| v + at).collect();
                (x, d)
            })
            .collect();
        for b in &self.blocks {
            [&b.qkv, &b.proj, &b.dense.up, &b.dense.down].into_iter().zip(&mut open).for_each(|(l, o)| l.by.open(o));
            all.par_iter_mut().for_each(|(x, d)| {
                b.norm.of(x, &mut d.a);
                b.qkv.of(&open[0], &d.a, &mut d.b);
                let [q, k, v] = [0, 1, 2].map(|i| Matrix::new(&d.b[i * WIDE..], 3 * WIDE));
                attend(q, k, v, TOKENS, &mut d.c);
                b.proj.of(&open[1], &d.c, &mut d.a);
                x.iter_mut().zip(&d.a).for_each(|(x, y)| *x += y);
                b.dense.add([&open[2], &open[3]], x, d);
            });
        }
        // One last question, the same for every picture: what is this?
        [&self.kv, &self.proj, &self.dense.up, &self.dense.down]
            .into_iter()
            .zip(&mut open)
            .for_each(|(l, o)| l.by.open(o));
        let (mut asked, mut q) = (vec![], vec![]);
        self.q.by.open(&mut q);
        self.q.of(&q, self.ask.exact(), &mut asked);
        all.par_iter_mut()
            .map(|(x, d)| {
                self.norm.of(x, &mut d.a);
                self.kv.of(&open[0], &d.a, &mut d.b);
                let [k, v] = [0, 1].map(|i| Matrix::new(&d.b[i * WIDE..], 2 * WIDE));
                attend(Matrix::new(&asked, WIDE), k, v, 1, &mut d.c);
                let mut y = vec![];
                self.proj.of(&open[1], &d.c, &mut y);
                self.dense.add([&open[2], &open[3]], &mut y, d);
                let long = y.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-9);
                std::array::from_fn(|i| y[i] / long)
            })
            .collect()
    }
}

/// A picture cut into squares, from -1 to 1. In each all the red comes first, then green, then blue.
fn patches(p: &[u8]) -> Vec<f32> {
    assert_eq!(p.len(), 3 * SIDE * SIDE);
    let mut out = Vec::with_capacity(p.len());
    for y in (0..SIDE).step_by(PATCH) {
        for x in (0..SIDE).step_by(PATCH) {
            for c in 0..3 {
                for row in y..y + PATCH {
                    let from = 3 * (row * SIDE + x) + c;
                    out.extend(p[from..].iter().step_by(3).take(PATCH).map(|v| f32::from(*v) / 127.5 - 1.0));
                }
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::link::Temp;

    #[test]
    fn it_is_fetched_once_and_never_anything_else() {
        let (site, tools) = (Temp::new("eye-site").unwrap(), Temp::new("eye-tools").unwrap());
        let slash = if cfg!(windows) { "/" } else { "" };
        let from = format!("file://{slash}{}", site.0.display()).replace('\\', "/");
        assert!(Eye::get_from(&from, &tools.0).unwrap_err().contains("connection"), "nothing there");
        std::fs::write(site.0.join(FILE), "not an eye").unwrap();
        assert!(Eye::get_from(&from, &tools.0).is_err());
        assert_eq!(std::fs::read_dir(&tools.0).unwrap().count(), 0, "what is not right is not kept");

        std::fs::copy(Path::new("assets").join(FILE), site.0.join(FILE)).unwrap();
        let got = Eye::get_from(&from, &tools.0).unwrap();
        assert_eq!(Eye::find(&tools.0).as_ref(), Some(&got));
        assert!(Eye::open(&got).is_ok());
    }

    #[test]
    fn matrices_are_multiplied_as_by_hand() {
        let numbers = |n: usize, k: f32| (0..n).map(|i| ((i * 37 % 23) as f32 - 11.0) * k).collect::<Vec<_>>();
        let [m, k, n] = [5, 19, 33];
        let (a, b) = (numbers(m * k, 0.1), numbers(k * n, 0.2));
        let by_hand = |i: usize, j: usize| (0..k).map(|l| a[i * k + l] * b[l * n + j]).sum::<f32>();
        // Wider than what goes in it, and with the second the other way round.
        let turned: Vec<f32> = (0..n * k).map(|i| b[i % k * n + i / k]).collect();
        for b in [Matrix::new(&b, n), Matrix::new(&turned, k).turn()] {
            let mut out = vec![7.0; m * (n + 2)];
            multiply([m, k, n], Matrix::new(&a, k), b, &mut out, n + 2);
            for (i, row) in out.chunks(n + 2).enumerate() {
                assert!((0..n).all(|j| (row[j] - by_hand(i, j)).abs() < 1e-3));
                assert_eq!(row[n..], [7.0; 2]);
            }
        }
    }
}
