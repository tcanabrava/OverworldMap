//! City blocks: a street grid, and each block filled according to its style.
//!
//! Blocks come from the street grid (see `street_grid`) and can be
//! slightly curved; inside one, `lx`/`ly` count texels from its streets.
//! What fills a block can come from a neighbouring district, and thins out
//! to detached houses where the city does.

use crate::cell::{Cell, Shade, Style};
use crate::noise::{hash, hash01, smoothstep};

/// Where a texel sits: its block, its position inside the block (texels
/// from the block's top/left street) and the block's size in texels.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Lot {
    pub bx: i64,
    pub by: i64,
    pub lx: i64,
    pub ly: i64,
    pub w: i64,
    pub h: i64,
    /// The texel itself, for per-texel variation.
    pub x: i64,
    pub y: i64,
}

/// Block size in texels (including the street on its top/left edge).
pub(crate) fn block_size(style: Style) -> (i64, i64) {
    match style {
        Style::OldTown | Style::Ruin => (7, 7),
        Style::Urban => (11, 10),
        Style::Suburb | Style::Village => (10, 7),
        Style::Towers | Style::Campus => (15, 13),
    }
}

/// A building's footprint inside a block, inclusive.
#[derive(Clone, Copy)]
struct Rect {
    x0: i64,
    y0: i64,
    x1: i64,
    y1: i64,
}

impl Rect {
    fn contains(self, x: i64, y: i64) -> bool {
        (self.x0..=self.x1).contains(&x) && (self.y0..=self.y1).contains(&y)
    }

    /// Lit on the top/left edge, shaded on the bottom/right: fake 3D.
    fn roof(self, style: Style, tone: u8, x: i64, y: i64) -> Option<Cell> {
        if !self.contains(x, y) {
            return None;
        }
        let shade = if x == self.x1 || y == self.y1 {
            Shade::Dark
        } else if x == self.x0 || y == self.y0 {
            Shade::Light
        } else {
            Shade::Flat
        };
        Some(Cell::Roof { style, shade, tone, level: 0 })
    }
}

fn r(x0: i64, y0: i64, x1: i64, y1: i64) -> Rect {
    Rect { x0, y0, x1, y1 }
}

/// The texel at `lot` of a block in `grid`'s street pattern, filled with
/// `style` buildings. `intensity` (0..1) is how built-up the block is: it
/// sets how many buildings stand there and, through the roof level, how tall.
///
/// Roof texels also return which building of the block they belong to, so
/// the 3D massing can rebuild each building as one shape.
pub(crate) fn block(seed: u64, lot: Lot, grid: Style, style: Style, intensity: f32) -> (Cell, Option<u8>) {
    let level = (intensity.clamp(0.0, 1.0) * f32::from(Cell::MAX_LEVEL)).round() as u8;
    match fill(seed, lot, grid, style, intensity) {
        (Cell::Roof { style, shade, tone, .. }, part) => (Cell::Roof { style, shade, tone, level }, Some(part)),
        (cell, _) => (cell, None),
    }
}

fn fill(seed: u64, lot: Lot, grid: Style, style: Style, intensity: f32) -> (Cell, u8) {
    let Lot { bx, by, lx, ly, w, h, x: u, y: v } = lot;
    let suburban = matches!(grid, Style::Suburb | Style::Village);
    // Suburbs only get a cross street every second block: longer blocks.
    if lx == 0 || (ly == 0 && (!suburban || by % 2 == 0)) {
        return (Cell::Street, 0);
    }
    // Towards the edge of a district, more and more blocks are detached
    // houses with that district's roofs instead of its full block type.
    let compact = !matches!(style, Style::Suburb | Style::Village | Style::Campus | Style::Ruin);
    if compact && hash01(seed ^ 43, bx, by) >= smoothstep(0.12, 0.45, intensity) {
        return house(seed, lot, style, intensity);
    }
    let hs = hash(seed ^ ((style as u64 + 1) * 7919), bx, by);
    let tone = ((hs >> 8) % 4) as u8;
    match style {
        Style::OldTown => {
            // Narrow houses side by side, sometimes around a courtyard.
            if hs.is_multiple_of(3) && (3..=w - 3).contains(&lx) && (3..=h - 3).contains(&ly) {
                return (Cell::Yard, 0);
            }
            let split = 2 + (hs >> 16) as i64 % (w - 4);
            let (part, rect) = if lx <= split { (0, r(1, 1, split, h - 1)) } else { (1, r(split + 1, 1, w - 1, h - 1)) };
            (rect.roof(style, (tone + part) % 4, lx, ly).unwrap_or(Cell::Yard), part)
        }
        Style::Urban => {
            if hs.is_multiple_of(9) {
                return (Cell::Park(if hash01(seed, u, v) > 0.6 { 3 } else { 9 }), 0);
            }
            // European perimeter block: buildings around an inner courtyard,
            // one building per side.
            let outer = r(1, 1, w - 2, h - 2);
            if !outer.contains(lx, ly) {
                return (Cell::Yard, 0);
            }
            let inner = r(4, 4, w - 5, h - 5);
            if inner.contains(lx, ly) {
                return (if hash01(seed ^ 3, u, v) > 0.7 { Cell::Park(3) } else { Cell::Yard }, 0);
            }
            let (part, side) = if ly < 4 {
                (0, r(1, 1, w - 2, 3))
            } else if ly > h - 5 {
                (1, r(1, h - 4, w - 2, h - 2))
            } else if lx < 4 {
                (2, r(1, 4, 3, h - 5))
            } else {
                (3, r(w - 4, 4, w - 2, h - 5))
            };
            let side_tone = (tone + part) % 4;
            (side.roof(style, side_tone, lx, ly).unwrap_or(Cell::Yard), part)
        }
        Style::Towers => {
            if hs.is_multiple_of(5) {
                return (Cell::Plaza, 0);
            }
            // One or two towers per block on a plaza / lawn.
            let a = r(2, 2, 2 + 4 + (hs % 3) as i64, h - 3);
            let b = r(w - 6, 2, w - 3, 2 + 3 + ((hs >> 3) % 4) as i64);
            if let Some(c) = a.roof(style, tone, lx, ly) {
                return (c, 0);
            }
            if hs & 32 != 0
                && let Some(c) = b.roof(style, (tone + 1) % 4, lx, ly)
            {
                return (c, 1);
            }
            (if (hs >> 6).is_multiple_of(2) { Cell::Plaza } else { Cell::Grass(1) }, 0)
        }
        Style::Campus => {
            let hall = r(3, 3, w - 4, 6);
            let wing = r(3, 7, 6, h - 3);
            match (hall.roof(style, tone, lx, ly), wing.roof(style, tone, lx, ly)) {
                (Some(c), _) => (c, 0),
                (_, Some(c)) => (c, 1),
                _ => (Cell::Park(9), 0),
            }
        }
        Style::Ruin => match r(1, 1, w - 2, h - 2).roof(style, tone, lx, ly) {
            Some(_) if hash01(seed ^ 23, u, v) < 0.3 => (Cell::Yard, 0),
            Some(c) => (c, 0),
            None => (Cell::Meadow(1), 0),
        },
        Style::Suburb | Style::Village => house(seed, lot, style, intensity),
    }
}

/// Two detached houses per block with gardens; fewer as intensity drops.
fn house(seed: u64, lot: Lot, style: Style, intensity: f32) -> (Cell, u8) {
    let Lot { lx, ly, w, h, x: u, y: v, .. } = lot;
    let slot = if lx < w / 2 { 0 } else { 1 };
    let (bx, by) = (lot.bx * 2 + slot, lot.by);
    let hs = hash(seed ^ 0x5EED, bx, by);
    let built = hash01(seed ^ 29, bx, by) < (0.3 + 0.9 * intensity).min(0.95);
    if built {
        let ox = slot * (w / 2) + 1 + (hs % 2) as i64;
        let oy = 1 + ((hs >> 8) % (h as u64 - 4)) as i64;
        if let Some(c) = r(ox, oy, ox + 2, oy + 2).roof(style, ((hs >> 20) % 4) as u8, lx, ly) {
            return (c, slot as u8);
        }
    }
    // Gardens, the odd tree.
    (if hash01(seed ^ 31, u, v) > 0.92 { Cell::Forest(3) } else { Cell::Grass(((hs >> 28) % 3) as u8) }, 0)
}
