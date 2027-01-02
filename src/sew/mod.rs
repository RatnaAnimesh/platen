//! The tailor: flat pattern pieces, cut from cloth, sewn together and hung on a body.
//!
//! `design` is what a person edits and a file holds. It is cut into a [`cloth::Garment`], which
//! `cloth` sews into particles and lets fall on a [`body::Body`]; `bake` turns the result into a mesh.
//! What it does was written down first, from public manuals: see `docs/garments.md`.

pub mod bake;
pub mod blocks;
pub mod body;
pub mod cloth;
pub mod design;
pub mod live;
mod person;
pub mod place;
pub mod tools;
pub mod trim;
