//! Classifying every texel of the city into a [`Cell`].
//!
//! Layers, from the top:
//! 1. rivers (with bridges where a road crosses),
//! 2. roads along the graph edges (streets, avenues, tram, rail),
//! 3. parks,
//! 4. city blocks where graph nodes are dense,
//! 5. forested valleys along the rivers,
//! 6. countryside: forests and a patchwork of fields.
//!
//! Built-up land follows a density gradient instead of thresholds, in the
//! spirit of the urban transect and land-use models (Lechner et al.,
//! *Procedural Modeling of Land Use in Cities*; Groenewegen et al., 2009).
//! Each block decides from the influence at its centre whether it is built,
//! which district's buildings fill it (in proportion to the districts'
//! influence, so cores stay pure and borders mix), and how intense
//! it is: few low houses at the edge, full blocks and tall roofs at the core.

use crate::cell::{Cell, Style};
use crate::geom::{Grid, P, dist2, seg_dist};
use crate::lots;
use crate::noise::{fbm, hash, hash01, smoothstep, value};
use tmz_map::{EdgeKind, Map};

/// Map units per semantic texel. The 3D renderer refines building outlines
/// into polygons rather than exposing this grid as stepped walls.
pub const TEXEL: f32 = 3.0;
/// Countryside drawn around the outermost nodes, in map units.
const MARGIN: f32 = 450.0;

/// The classified terrain: `width` x `height` texels starting at `origin`
/// (map coordinates of the top-left corner), `texel` map units each.
pub struct Terrain {
    pub origin: [f32; 2],
    pub texel: f32,
    pub width: usize,
    pub height: usize,
    pub cells: Vec<Cell>,
}

impl Terrain {
    pub fn cell(&self, x: usize, y: usize) -> Cell {
        self.cells[y * self.width + x]
    }

    /// Size in map units.
    pub fn size(&self) -> [f32; 2] {
        [self.width as f32 * self.texel, self.height as f32 * self.texel]
    }

    /// Centre in map units.
    pub fn centre(&self) -> [f32; 2] {
        let s = self.size();
        [self.origin[0] + s[0] / 2.0, self.origin[1] + s[1] / 2.0]
    }
}

struct NodeInfo {
    pos: P,
    sigma: f32,
    style: Style,
    /// Rotation of the district's street grid, so neighbourhoods don't align.
    angle: f32,
    /// Campus around universities, ruins around squats.
    special: Option<(Style, f32)>,
}

/// Everything the per-texel classification needs.
struct Ctx {
    seed: u64,
    nodes: Vec<NodeInfo>,
    grid: Grid,
    rivers: Vec<(P, P)>,
    forests: Vec<(P, f32)>,
    parks: Vec<(P, f32)>,
}

/// Builds the terrain for a map. Deterministic for a given `seed`.
pub fn generate(map: &Map, seed: u64) -> Terrain {
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for n in &map.nodes {
        for k in 0..2 {
            lo[k] = lo[k].min(n.pos[k]);
            hi[k] = hi[k].max(n.pos[k]);
        }
    }
    if map.nodes.is_empty() {
        (lo, hi) = ([0.0; 2], [1.0; 2]);
    }
    let origin = [lo[0] - MARGIN, lo[1] - MARGIN];
    let size = [hi[0] - lo[0] + 2.0 * MARGIN, hi[1] - lo[1] + 2.0 * MARGIN];
    let width = (size[0] / TEXEL).ceil() as usize;
    let height = (size[1] / TEXEL).ceil() as usize;

    let style_of = |district: &Option<String>| {
        map.districts
            .iter()
            .find(|d| Some(&d.id) == district.as_ref())
            .and_then(|d| d.style.as_deref())
            .map(Style::from_id)
            .unwrap_or(Style::Urban)
    };
    let nodes: Vec<NodeInfo> = map
        .nodes
        .iter()
        .map(|n| {
            let style = style_of(&n.district);
            let sigma = match (style, n.kind.as_str()) {
                (Style::Village, _) => 55.0,
                (_, "street") => 72.0,
                _ => 92.0,
            };
            let special = match n.kind.as_str() {
                "university" => Some((Style::Campus, 75.0)),
                "abandoned" => Some((Style::Ruin, 30.0)),
                _ => None,
            };
            let district = n.district.as_deref().unwrap_or("");
            let id_hash = district.bytes().fold(0i64, |h, b| h.wrapping_mul(31).wrapping_add(b as i64));
            let angle = (hash01(seed ^ 41, id_hash, 0) - 0.5) * 0.9;
            NodeInfo { pos: n.pos, sigma, style, angle, special }
        })
        .collect();
    let points: Vec<P> = nodes.iter().map(|n| n.pos).collect();
    let ctx = Ctx {
        seed,
        grid: Grid::new(&points, origin, size, 160.0),
        nodes,
        rivers: map.rivers.iter().flat_map(|r| r.points.windows(2).map(|w| (w[0], w[1]))).collect(),
        forests: map.areas.iter().filter(|a| a.kind == "forest").map(|a| (a.pos, a.radius)).collect(),
        parks: map.areas.iter().filter(|a| a.kind == "park").map(|a| (a.pos, a.radius)).collect(),
    };

    let roads = rasterize_roads(map, origin, width, height);
    let mut cells = Vec::with_capacity(width * height);
    for y in 0..height {
        for x in 0..width {
            let p = [origin[0] + (x as f32 + 0.5) * TEXEL, origin[1] + (y as f32 + 0.5) * TEXEL];
            cells.push(ctx.classify(x as i64, y as i64, p, roads[y * width + x]));
        }
    }
    Terrain { origin, texel: TEXEL, width, height, cells }
}

/// Road codes per texel: 0 none, 1 street, 2 avenue, 3 tram, 4 rail.
fn rasterize_roads(map: &Map, origin: P, width: usize, height: usize) -> Vec<u8> {
    let mut roads = vec![0u8; width * height];
    // Later kinds draw over earlier ones.
    let order = [(EdgeKind::Walk, 2.4, 1), (EdgeKind::Bus, 3.4, 2), (EdgeKind::Train, 3.6, 4), (EdgeKind::Tram, 2.2, 3)];
    for (kind, half_width, code) in order {
        for e in map.edges.iter().filter(|e| e.kind == kind) {
            let (Some(a), Some(b)) = (map.node(&e.a), map.node(&e.b)) else { continue };
            let (a, b) = (a.pos, b.pos);
            let to_texel = |v: f32, o: f32| ((v - o) / TEXEL).floor() as i64;
            let x0 = to_texel(a[0].min(b[0]) - half_width, origin[0]).max(0);
            let x1 = to_texel(a[0].max(b[0]) + half_width, origin[0]).min(width as i64 - 1);
            let y0 = to_texel(a[1].min(b[1]) - half_width, origin[1]).max(0);
            let y1 = to_texel(a[1].max(b[1]) + half_width, origin[1]).min(height as i64 - 1);
            for y in y0..=y1 {
                for x in x0..=x1 {
                    let p = [origin[0] + (x as f32 + 0.5) * TEXEL, origin[1] + (y as f32 + 0.5) * TEXEL];
                    if seg_dist(p, a, b) <= half_width {
                        roads[y as usize * width + x as usize] = code;
                    }
                }
            }
        }
    }
    roads
}

/// What the graph nodes around a point contribute.
struct Influence {
    /// How built-up the point is (0..1): the strongest node's falloff.
    density: f32,
    /// Summed falloff of every nearby node, per style (`style as usize`).
    weights: [f32; Style::ALL.len()],
    /// Street grid style and rotation of the strongest node.
    grid: Style,
    angle: f32,
    /// Campus around universities, ruins around squats.
    special: Option<Style>,
}

impl Influence {
    /// A style drawn in proportion to the weights, for `roll` in 0..1. The
    /// Gaussian falloff keeps district cores nearly pure.
    fn pick(&self, roll: f32) -> Style {
        let total: f32 = self.weights.iter().sum();
        if total <= 0.0 {
            return self.grid;
        }
        let mut left = roll * total;
        for (style, weight) in Style::ALL.into_iter().zip(self.weights) {
            left -= weight;
            if left < 0.0 {
                return style;
            }
        }
        self.grid
    }
}

impl Ctx {
    fn influence(&self, p: P) -> Influence {
        let mut influence = Influence {
            density: 0.0,
            weights: [0.0; Style::ALL.len()],
            grid: Style::Urban,
            angle: 0.0,
            special: None,
        };
        for i in self.grid.near(p, 280.0) {
            let n = &self.nodes[i];
            let d2 = dist2(p, n.pos);
            let v = (-d2 / (2.0 * n.sigma * n.sigma)).exp();
            influence.weights[n.style as usize] += v;
            if v > influence.density {
                influence.density = v;
                influence.grid = n.style;
                influence.angle = n.angle;
            }
            if let Some((style, radius)) = n.special
                && d2 < radius * radius
            {
                influence.special = Some(style);
            }
        }
        influence
    }

    /// Density with a little noise, so the city edge isn't a perfect circle.
    fn noisy_density(&self, influence: &Influence, p: P) -> f32 {
        influence.density + (value(self.seed ^ 11, p[0], p[1], 140.0) - 0.5) * 0.16
    }

    fn river_distance(&self, p: P) -> f32 {
        self.rivers.iter().map(|(a, b)| seg_dist(p, *a, *b)).fold(f32::MAX, f32::min)
    }

    fn in_area(areas: &[(P, f32)], p: P) -> f32 {
        areas
            .iter()
            .map(|(c, r)| (1.0 - dist2(p, *c).sqrt() / r).clamp(0.0, 1.0))
            .fold(0.0, f32::max)
    }

    fn classify(&self, x: i64, y: i64, p: P, road: u8) -> Cell {
        let seed = self.seed;
        let river = self.river_distance(p);
        if river < 7.0 {
            return if road > 0 { Cell::Bridge } else { Cell::Water((hash(seed, x, y) % 3) as u8) };
        }
        match road {
            1 => return Cell::Street,
            2 => return Cell::Avenue,
            3 => return Cell::Tram,
            4 => return Cell::Rail { tie: (x + y) % 3 == 0 },
            _ => {}
        }
        if river < 11.0 {
            return Cell::Bank;
        }
        if Self::in_area(&self.parks, p) > 0.0 {
            return Cell::Park(tree_variation(seed, x, y, 0.35));
        }

        let here = self.influence(p);
        // The district's street grid is rotated: work in its coordinates.
        let (sin, cos) = here.angle.sin_cos();
        let (fu, fv) = (x as f32 * cos + y as f32 * sin, y as f32 * cos - x as f32 * sin);
        let (u, v) = (fu.floor() as i64, fv.floor() as i64);
        if let Some(s) = here.special
            && self.noisy_density(&here, p) > 0.15
        {
            return lots::block(seed, u, v, s, s, 1.0);
        }
        // Decide per block, from its centre, so every block is whole.
        let (w, h) = lots::block_size(here.grid);
        let (bx, by) = (u.div_euclid(w), v.div_euclid(h));
        let (du, dv) = ((bx * w) as f32 + w as f32 * 0.5 - fu, (by * h) as f32 + h as f32 * 0.5 - fv);
        let centre = [p[0] + (du * cos - dv * sin) * TEXEL, p[1] + (du * sin + dv * cos) * TEXEL];
        let block = self.influence(centre);
        let density = self.noisy_density(&block, centre);
        let key = seed ^ (here.grid as u64 + 1).wrapping_mul(0x9E37_79B9);
        if hash01(key ^ 37, bx, by) < smoothstep(0.2, 0.46, density) {
            let style = block.pick(hash01(key ^ 41, bx, by));
            // A block borrowed from a neighbouring district is only as
            // intense as that district's influence here: no lone towers.
            let own = density.min(block.weights[style as usize]);
            let intensity = smoothstep(0.2, 0.9, own);
            return lots::block(seed, u, v, here.grid, style, intensity);
        }
        // Luxembourg's valleys are steep and wooded.
        if river < 95.0 && fbm(seed ^ 5, p[0], p[1], 60.0) < 0.78 {
            return Cell::Forest(tree_variation(seed, x, y, 1.0));
        }
        self.countryside(x, y, p)
    }

    fn countryside(&self, x: i64, y: i64, p: P) -> Cell {
        let seed = self.seed;
        let forest = fbm(seed ^ 7, p[0], p[1], 260.0) + Self::in_area(&self.forests, p) * 0.7;
        if forest > 0.62 {
            return Cell::Forest(tree_variation(seed, x, y, 1.0));
        }
        // Patchwork of fields with hedges, slightly wobbly.
        let wobble = (value(seed ^ 3, p[0], p[1], 90.0) * 6.0) as i64;
        let (fw, fh) = (34, 22);
        let (fx, fy) = ((x + wobble).div_euclid(fw), (y + wobble / 2).div_euclid(fh));
        let (lx, ly) = ((x + wobble).rem_euclid(fw), (y + wobble / 2).rem_euclid(fh));
        let field = hash(seed ^ 13, fx, fy);
        if (lx == 0 || ly == 0) && !field.is_multiple_of(3) {
            return Cell::Hedge;
        }
        let crop = (field % 6) as u8;
        if crop >= 4 {
            return Cell::Meadow((hash(seed, x, y) % 3) as u8);
        }
        let stripe = if field & 64 == 0 { x % 3 == 0 } else { y % 3 == 0 };
        Cell::Field { crop, stripe }
    }
}

/// Tree texture: 0 shadow, 1-2 leaves, 3 highlight. `density` < 1 leaves
/// gaps (value 9 = lawn) for parks.
fn tree_variation(seed: u64, x: i64, y: i64, density: f32) -> u8 {
    let clump = hash01(seed ^ 17, x.div_euclid(2), y.div_euclid(2));
    if clump > density {
        return 9;
    }
    match hash01(seed, x, y) {
        v if v < 0.22 => 0,
        v if v > 0.82 => 3,
        v if v > 0.5 => 2,
        _ => 1,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fixtures::map;

    #[test]
    #[ignore = "requires OVERWORLD_CITY_FIXTURES"]
    fn luxembourg_terrain_has_everything() {
        let t = generate(&map(), 1);
        assert_eq!(t.cells.len(), t.width * t.height);
        let count = |f: &dyn Fn(Cell) -> bool| t.cells.iter().filter(|c| f(**c)).count();
        let total = t.cells.len() as f32;
        let water = count(&|c| c.is_water()) as f32 / total;
        let roofs = count(&|c| c.is_roof()) as f32 / total;
        let roads = count(&|c| c.is_road()) as f32 / total;
        let green = count(&|c| matches!(c, Cell::Forest(_) | Cell::Field { .. } | Cell::Meadow(_))) as f32 / total;
        assert!(water > 0.001 && water < 0.05, "water {water}");
        // Playable buildings are sparse destinations, rather than the former dense stop grid.
        assert!(roofs > 0.04, "roofs {roofs}");
        assert!(roads > 0.03, "roads {roads}");
        assert!(green > 0.25, "countryside {green}");
    }

    #[test]
    #[ignore = "requires OVERWORLD_CITY_FIXTURES"]
    fn same_seed_same_terrain() {
        let m = map();
        assert!(generate(&m, 5).cells == generate(&m, 5).cells);
    }
}
