//! Deterministic tree placement on forest ground, with room for roads and buildings.
use crate::{BuildingFootprint, Cell, Terrain, real::RealCity};

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tree {
    /// World position, with map Y inverted.
    pub position: [f32; 3],
    pub variation: u32,
}

impl Tree {
    pub fn height(self) -> f32 {
        11. + (self.variation % 12) as f32
    }

    pub fn evergreen(self) -> bool {
        (self.variation >> 8).is_multiple_of(4)
    }
}

pub(crate) fn plant(
    terrain: &Terrain,
    real: Option<&RealCity>,
    buildings: &[(BuildingFootprint, u8)],
) -> Vec<Tree> {
    const SPACING: f32 = 16.;
    const CLEARANCE: f32 = 8.;
    let size = terrain.size();
    let width = (size[0] / SPACING).ceil() as usize;
    let height = (size[1] / SPACING).ceil() as usize;
    let [ox, oy] = terrain.origin;
    let mut trees = vec![None; width * height];
    for y in 0..height {
        for x in 0..width {
            // An integer avalanche gives stable shape and placement across seasons.
            let mut variation =
                (x as u32).wrapping_mul(0x9e37_79b9) ^ (y as u32).wrapping_mul(0x85eb_ca6b);
            variation ^= variation >> 16;
            variation = variation.wrapping_mul(0x7feb_352d);
            variation ^= variation >> 15;
            variation = variation.wrapping_mul(0x846c_a68b);
            variation ^= variation >> 16;
            let jitter = |shift| 0.15 + ((variation >> shift) & 255u32) as f32 * (0.7 / 255.);
            let p = [
                ox + (x as f32 + jitter(0)) * SPACING,
                oy + (y as f32 + jitter(16)) * SPACING,
            ];
            let tx = ((p[0] - ox) / terrain.texel) as usize;
            let ty = ((p[1] - oy) / terrain.texel) as usize;
            if tx < terrain.width
                && ty < terrain.height
                && matches!(terrain.cell(tx, ty), Cell::Forest(_))
            {
                trees[y * width + x] = Some(Tree {
                    position: [p[0], -p[1], real.map_or(0., |city| city.elevation(p))],
                    variation,
                });
            }
        }
    }
    let mut clear = |min: [f32; 2], max: [f32; 2], overlaps: &dyn Fn([f32; 2]) -> bool| {
        let tile = |p: f32, origin: f32, limit: usize| {
            ((p - origin) / SPACING).floor().clamp(0., limit as f32) as usize
        };
        let x0 = tile(min[0], ox, width);
        let x1 = (tile(max[0], ox, width) + 1).min(width);
        let y0 = tile(min[1], oy, height);
        let y1 = (tile(max[1], oy, height) + 1).min(height);
        for y in y0..y1 {
            for x in x0..x1 {
                let tree = &mut trees[y * width + x];
                if tree.is_some_and(|tree| overlaps([tree.position[0], -tree.position[1]])) {
                    *tree = None;
                }
            }
        }
    };
    for (building, _) in buildings {
        let mut min = [f32::INFINITY; 2];
        let mut max = [f32::NEG_INFINITY; 2];
        for point in building.rings.iter().flatten() {
            for axis in 0..2 {
                min[axis] = min[axis].min(point[axis] - CLEARANCE);
                max[axis] = max[axis].max(point[axis] + CLEARANCE);
            }
        }
        clear(min, max, &|p| {
            (0..2).all(|i| p[i] >= min[i] && p[i] <= max[i])
        });
    }
    if let Some(city) = real {
        for road in &city.roads {
            let radius = road.width * 0.5 + CLEARANCE;
            let min = std::array::from_fn(|i| road.a[i].min(road.b[i]) - radius);
            let max = std::array::from_fn(|i| road.a[i].max(road.b[i]) + radius);
            let d = [road.b[0] - road.a[0], road.b[1] - road.a[1]];
            let length_sq = d[0] * d[0] + d[1] * d[1];
            clear(min, max, &|p| {
                let t = ((p[0] - road.a[0]) * d[0] + (p[1] - road.a[1]) * d[1])
                    / length_sq.max(f32::EPSILON);
                let t = t.clamp(0., 1.);
                crate::geom::dist2(p, [road.a[0] + t * d[0], road.a[1] + t * d[1]])
                    <= radius * radius
            });
        }
    }
    trees.into_iter().flatten().collect()
}
