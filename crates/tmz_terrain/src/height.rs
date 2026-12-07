//! CityGen-style instance-conditioned height synthesis over the semantic field.
use crate::{Cell, Style, Terrain};

/// Wall height of one building, from its style, its roof level and a
/// variation in 0..1.
pub(crate) fn instance_height(style: Style, level: u8, variation: f32) -> f32 {
    let (base, range) = match style {
        Style::Towers => (30.0, 90.0),
        Style::Urban => (12.0, 18.0),
        Style::OldTown => (9.0, 12.0),
        Style::Campus => (9.0, 9.0),
        Style::Ruin => (3.0, 6.0),
        _ => (4.0, 5.0),
    };
    // Buildings shrink smoothly from the district core to its edge,
    // so neighbouring styles meet at similar heights.
    let k = 0.4 + 0.6 * f32::from(level.min(Cell::MAX_LEVEL)) / f32::from(Cell::MAX_LEVEL);
    (base * k).max(3.0) + (variation * range * k / 3.0).floor() * 3.0
}

impl Terrain {
    /// Heights in map units. Connected roofs of the same style and tone form
    /// an instance; all its texels receive the same deterministic height.
    pub fn heights(&self, seed: u64) -> Vec<f32> {
        let mut heights = vec![0.0; self.cells.len()];
        let mut seen = vec![false; self.cells.len()];
        for start in 0..self.cells.len() {
            if seen[start] {
                continue;
            }
            let Cell::Roof { style, tone, level, .. } = self.cells[start] else {
                continue;
            };
            let variation = crate::noise::hash01(
                seed,
                (start % self.width) as i64,
                (start / self.width) as i64,
            );
            let height = instance_height(style, level, variation);
            let mut stack = vec![start];
            seen[start] = true;
            while let Some(i) = stack.pop() {
                heights[i] = height;
                let (x, y) = (i % self.width, i / self.width);
                for (nx, ny) in [
                    (x.wrapping_sub(1), y),
                    (x + 1, y),
                    (x, y.wrapping_sub(1)),
                    (x, y + 1),
                ] {
                    if nx >= self.width || ny >= self.height {
                        continue;
                    }
                    let j = ny * self.width + nx;
                    if !seen[j]
                        && matches!(self.cells[j], Cell::Roof { style: s, tone: t, .. } if s == style && t == tone)
                    {
                        seen[j] = true;
                        stack.push(j);
                    }
                }
            }
        }
        heights
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Shade;

    #[test]
    fn instance_height_ignores_roof_shading_and_leaves_roads_clear() {
        let roof = |shade| Cell::Roof {
            style: Style::Urban,
            tone: 1,
            shade,
            level: Cell::MAX_LEVEL,
        };
        let terrain = Terrain {
            origin: [0.0; 2],
            texel: 3.0,
            width: 3,
            height: 2,
            cells: vec![
                roof(Shade::Light),
                roof(Shade::Flat),
                Cell::Street,
                Cell::Grass(0),
                roof(Shade::Dark),
                Cell::Water(0),
            ],
        };
        let heights = terrain.heights(1867);
        assert!((12.0..=30.0).contains(&heights[0]));
        assert_eq!(heights[0], heights[1]);
        assert_eq!(heights[1], heights[4]);
        for index in [2, 3, 5] {
            assert_eq!(heights[index], 0.0);
        }
        assert_eq!(heights, terrain.heights(1867));
    }

    #[test]
    fn towers_are_taller_than_detached_houses() {
        let terrain = Terrain {
            origin: [0.0; 2],
            texel: 3.0,
            width: 2,
            height: 1,
            cells: vec![
                Cell::Roof {
                    style: Style::Towers,
                    tone: 0,
                    shade: Shade::Flat,
                    level: Cell::MAX_LEVEL,
                },
                Cell::Roof {
                    style: Style::Suburb,
                    tone: 0,
                    shade: Shade::Flat,
                    level: Cell::MAX_LEVEL,
                },
            ],
        };
        for seed in 0..32 {
            let heights = terrain.heights(seed);
            assert!(heights[0] > heights[1]);
            assert!(heights[0] < 130.0, "navigation plane must clear roofs");
        }
    }

    #[test]
    fn buildings_shrink_towards_the_district_edge() {
        let tower = |level| Cell::Roof { style: Style::Towers, tone: 0, shade: Shade::Flat, level };
        let terrain = Terrain {
            origin: [0.0; 2],
            texel: 3.0,
            width: 3,
            height: 1,
            cells: vec![tower(Cell::MAX_LEVEL), Cell::Street, tower(0)],
        };
        let (mut core, mut edge) = (0.0, 0.0);
        for seed in 0..64 {
            let heights = terrain.heights(seed);
            assert!(heights[2] >= 3.0);
            core += heights[0];
            edge += heights[2];
        }
        assert!(edge < core * 0.6, "core {core}, edge {edge}");
    }
}
