//! City blocks: a street grid, and each block filled according to its style.
//!
//! Coordinates here are texels in the district's (rotated) grid.

use crate::cell::{Cell, Shade, Style};
use crate::noise::{hash, hash01};

/// Block size in texels (including the street on its top/left edge).
fn block_size(style: Style) -> (i64, i64) {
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
        Some(Cell::Roof { style, shade, tone })
    }
}

fn r(x0: i64, y0: i64, x1: i64, y1: i64) -> Rect {
    Rect { x0, y0, x1, y1 }
}

/// The texel at (`u`, `v`) inside a built-up area of the given style.
pub(crate) fn block(seed: u64, u: i64, v: i64, style: Style, density: f32) -> Cell {
    let (w, h) = block_size(style);
    let (lx, ly) = (u.rem_euclid(w), v.rem_euclid(h));
    let (bx, by) = (u.div_euclid(w), v.div_euclid(h));
    let suburban = matches!(style, Style::Suburb | Style::Village);
    // Suburbs only get a cross street every second block: longer blocks.
    if lx == 0 || (ly == 0 && (!suburban || by % 2 == 0)) {
        return Cell::Street;
    }
    let hs = hash(seed ^ ((style as u64 + 1) * 7919), bx, by);
    let tone = ((hs >> 8) % 4) as u8;
    match style {
        Style::OldTown => {
            // Narrow houses side by side, sometimes around a courtyard.
            if hs.is_multiple_of(3) && (3..=w - 3).contains(&lx) && (3..=h - 3).contains(&ly) {
                return Cell::Yard;
            }
            let split = 2 + (hs >> 16) as i64 % (w - 4);
            let (part, rect) = if lx <= split { (0, r(1, 1, split, h - 1)) } else { (1, r(split + 1, 1, w - 1, h - 1)) };
            rect.roof(style, (tone + part) % 4, lx, ly).unwrap_or(Cell::Yard)
        }
        Style::Urban => {
            if hs.is_multiple_of(9) {
                return Cell::Park(if hash01(seed, u, v) > 0.6 { 3 } else { 9 });
            }
            // European perimeter block: buildings around an inner courtyard,
            // one building per side.
            let outer = r(1, 1, w - 2, h - 2);
            if !outer.contains(lx, ly) {
                return Cell::Yard;
            }
            let inner = r(4, 4, w - 5, h - 5);
            if inner.contains(lx, ly) {
                return if hash01(seed ^ 3, u, v) > 0.7 { Cell::Park(3) } else { Cell::Yard };
            }
            let side = if ly < 4 {
                r(1, 1, w - 2, 3)
            } else if ly > h - 5 {
                r(1, h - 4, w - 2, h - 2)
            } else if lx < 4 {
                r(1, 4, 3, h - 5)
            } else {
                r(w - 4, 4, w - 2, h - 5)
            };
            let side_tone = (tone + (side.y0 + side.x0) as u8) % 4;
            side.roof(style, side_tone, lx, ly).unwrap_or(Cell::Yard)
        }
        Style::Towers => {
            if hs.is_multiple_of(5) {
                return Cell::Plaza;
            }
            // One or two towers per block on a plaza / lawn.
            let a = r(2, 2, 2 + 4 + (hs % 3) as i64, h - 3);
            let b = r(w - 6, 2, w - 3, 2 + 3 + ((hs >> 3) % 4) as i64);
            if let Some(c) = a.roof(style, tone, lx, ly) {
                return c;
            }
            if hs & 32 != 0
                && let Some(c) = b.roof(style, (tone + 1) % 4, lx, ly)
            {
                return c;
            }
            if (hs >> 6).is_multiple_of(2) { Cell::Plaza } else { Cell::Grass(1) }
        }
        Style::Campus => {
            let hall = r(3, 3, w - 4, 6);
            let wing = r(3, 7, 6, h - 3);
            hall.roof(style, tone, lx, ly).or_else(|| wing.roof(style, tone, lx, ly)).unwrap_or(Cell::Park(9))
        }
        Style::Ruin => match r(1, 1, w - 2, h - 2).roof(style, tone, lx, ly) {
            Some(_) if hash01(seed ^ 23, u, v) < 0.3 => Cell::Yard,
            Some(c) => c,
            None => Cell::Meadow(1),
        },
        Style::Suburb | Style::Village => house(seed, u, v, style, density),
    }
}

/// Two detached houses per block with gardens; fewer as density drops.
fn house(seed: u64, u: i64, v: i64, style: Style, density: f32) -> Cell {
    let (w, h) = block_size(style);
    let (lx, ly) = (u.rem_euclid(w), v.rem_euclid(h));
    let slot = if lx < w / 2 { 0 } else { 1 };
    let (bx, by) = (u.div_euclid(w) * 2 + slot, v.div_euclid(h));
    let hs = hash(seed ^ 0x5EED, bx, by);
    let built = hash01(seed ^ 29, bx, by) < (density * 1.7).min(0.95);
    if built {
        let ox = slot * (w / 2) + 1 + (hs % 2) as i64;
        let oy = 1 + ((hs >> 8) % (h as u64 - 4)) as i64;
        if let Some(c) = r(ox, oy, ox + 2, oy + 2).roof(style, ((hs >> 20) % 4) as u8, lx, ly) {
            return c;
        }
    }
    // Gardens, the odd tree.
    if hash01(seed ^ 31, u, v) > 0.92 { Cell::Forest(3) } else { Cell::Grass(((hs >> 28) % 3) as u8) }
}

/// The edge of the city: scattered suburban blocks on their own streets.
pub(crate) fn fringe(seed: u64, u: i64, v: i64, density: f32) -> Option<Cell> {
    let (w, h) = block_size(Style::Suburb);
    let (bx, by) = (u.div_euclid(w), v.div_euclid(h * 2));
    // Whole blocks are either part of the suburb or still countryside.
    if hash01(seed ^ 37, bx, by) > (density - 0.28) * 4.0 {
        return None;
    }
    Some(block(seed, u, v, Style::Suburb, density * 0.6))
}
