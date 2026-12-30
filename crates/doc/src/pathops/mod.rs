//! Path operations on Bezier contours: for now the boolean operations (union, intersection,
//! difference), which keep the paths' curves. Used inside FireCraft (an emoji's outline is the
//! union of its colored layers); Modify > Combine Paths' Union,
//! Intersect, Punch and Crop are still to come (Join and Split are in the engine's `combine.rs`).
//!
//! Adapted from FirePixel (https://github.com/Zignixx/firepixel, Apache-2.0, v0.2.24):
//! `fp-vector/src/pathops/boolean.rs` and `geom.rs`, and `CubicBez` from `fp-geom/src/bezier.rs`.
//! FireCraft's changes: comments in English, only the parts used here, `union_all` for many
//! shapes at once; see ATTRIBUTION.md.

// Contour nodes and segments are indexed from loop bounds and modulo their counts, which
// clippy::indexing_slicing can't see.
#![allow(clippy::indexing_slicing)]

pub mod bezier;
pub mod boolean;
pub mod geom;

pub use bezier::CubicBez;
pub use boolean::{BoolOp, FillRule, GRID, Region, boolean, union_all};
pub use geom::{Contour, Node};
