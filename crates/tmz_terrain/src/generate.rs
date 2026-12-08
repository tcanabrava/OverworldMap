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
//!
//! Blocks come from one street grid for the whole map (`street_grid`), whose
//! direction field blends the districts' grids and lines up with nearby
//! roads and rivers.

use crate::cell::{Cell, Style};
use crate::theme::Theme;
use std::sync::Arc;
use crate::geom::{Grid, P, dist2, seg_dist};
use crate::lots::{self, Lot};
use crate::street_grid::{Frame, StreetGrid};
use std::collections::HashMap;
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
    /// What the cells' styles and colours mean.
    pub theme: Arc<Theme>,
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
    /// A style that takes over nearby (the theme's `around`).
    special: Option<(Style, f32)>,
}

/// Everything the per-texel classification needs.
struct Ctx {
    seed: u64,
    theme: Arc<Theme>,
    nodes: Vec<NodeInfo>,
    grid: Grid,
    rivers: Vec<(P, P)>,
    forests: Vec<(P, f32)>,
    parks: Vec<(P, f32)>,
    /// Clear circles for the game's own models.
    landmarks: Vec<(P, f32)>,
    /// Roads and riverbanks the street grid lines up with nearby.
    guides: Vec<Guide>,
}

/// A straight piece of road or river that nearby streets run along (a
/// polyline basis field in Chen et al.'s terms).
struct Guide {
    a: P,
    b: P,
    /// Direction in radians, map coordinates.
    angle: f32,
    length: f32,
    /// How far its pull reaches, in map units.
    reach: f32,
    /// How strongly it pulls compared with a district's own grid.
    strength: f32,
}

impl Guide {
    /// Its pull at `p`, if within reach. Fades near the ends, where roads
    /// meet at a node in every direction.
    fn weight(&self, p: P) -> Option<f32> {
        if self.length < 1.0 {
            return None;
        }
        let (dx, dy) = ((self.b[0] - self.a[0]) / self.length, (self.b[1] - self.a[1]) / self.length);
        let along = (p[0] - self.a[0]) * dx + (p[1] - self.a[1]) * dy;
        if along < 0.0 || along > self.length {
            return None;
        }
        let across = ((p[0] - self.a[0]) * dy - (p[1] - self.a[1]) * dx).abs();
        if across > 3.0 * self.reach {
            return None;
        }
        let ends = smoothstep(0.0, 30.0, along.min(self.length - along));
        Some(self.strength * ends * (-across * across / (2.0 * self.reach * self.reach)).exp())
    }

    fn new(a: P, b: P, reach: f32, strength: f32) -> Self {
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        Guide { a, b, angle: dy.atan2(dx), length: dx.hypot(dy), reach, strength }
    }
}

/// Builds the terrain for a map. Deterministic for a given `seed`.
pub fn generate(map: &Map, seed: u64) -> Terrain {
    generate_city(map, seed, crate::theme::builtin()).0
}

/// [`generate`] with your own [`Theme`].
pub fn generate_themed(map: &Map, seed: u64, theme: &Arc<Theme>) -> Terrain {
    generate_city(map, seed, theme).0
}

/// Fields as shapes, for a renderer that draws their edges sharp instead
/// of from texels.
pub(crate) struct FieldLayer {
    /// Street-grid coordinates `(u, v)` on a lattice every `step` texels,
    /// `columns` x `rows`, interpolated bilinearly between (texel
    /// coordinates divided by `step`, clamped to the lattice).
    pub lattice: (usize, usize, usize, Vec<[f32; 2]>),
    /// 1 + index into `fields` for texels drawn from their field, else 0.
    pub ids: Vec<u32>,
    /// The cells with hedges, tracks and furrows taken out: each field's
    /// plain ground.
    pub under: Vec<Cell>,
    pub fields: Vec<FieldShape>,
}

/// One field: its rectangle in grid coordinates (`u0, v0, u1, v1`), what
/// to draw along it ([`FieldShape::HEDGE`]...) and the furrow period in map
/// units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct FieldShape {
    pub rect: [f32; 4],
    pub flags: u32,
    pub period: f32,
}

impl FieldShape {
    /// A hedge along the `u0` and `v0` edges.
    pub const HEDGE: u32 = 1;
    /// A track along the `u0` edge.
    pub const TRACK_U: u32 = 2;
    /// A track along the `v0` edge.
    pub const TRACK_V: u32 = 4;
    pub const FURROWS: u32 = 8;
    /// Furrows run along `u` (bands of constant `v`).
    pub const FURROWS_ALONG_U: u32 = 16;
    /// A farmstead in the corner: its yard spans texels 2..15 from the `u0`
    /// edge and 2..12 from the `v0` edge (see `farmstead`; the view draws
    /// it from the same numbers).
    pub const FARM: u32 = 32;
}

/// A classified texel: its cell, which building it belongs to, and which
/// field draws it, with the field's plain ground there.
struct Texel {
    cell: Cell,
    building: Option<(i64, i64, u8)>,
    field: Option<(u64, Cell, FieldShape)>,
}

impl From<Cell> for Texel {
    fn from(cell: Cell) -> Self {
        Texel { cell, building: None, field: None }
    }
}

/// The terrain and its buildings as 3D shapes.
pub(crate) fn generate_city(map: &Map, seed: u64, theme: &Arc<Theme>) -> (Terrain, Vec<Site>, FieldLayer) {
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
        theme.style(
            map.districts
                .iter()
                .find(|d| Some(&d.id) == district.as_ref())
                .and_then(|d| d.style.as_deref()),
        )
    };
    let nodes: Vec<NodeInfo> = map
        .nodes
        .iter()
        .map(|n| {
            let style = style_of(&n.district);
            let reach = theme.spec(style).reach;
            let sigma = if n.kind == "street" { reach[1] } else { reach[0] };
            let special = theme
                .around
                .iter()
                .find(|a| a.kind == n.kind)
                .and_then(|a| Some((theme.style_named(&a.style)?, a.radius)));
            let district = n.district.as_deref().unwrap_or("");
            let id_hash = district.bytes().fold(0i64, |h, b| h.wrapping_mul(31).wrapping_add(b as i64));
            let angle = (hash01(seed ^ 41, id_hash, 0) - 0.5) * 0.9;
            NodeInfo { pos: n.pos, sigma, style, angle, special }
        })
        .collect();
    let points: Vec<P> = nodes.iter().map(|n| n.pos).collect();
    let rivers: Vec<(P, P)> = map.rivers.iter().flat_map(|r| r.points.windows(2).map(|w| (w[0], w[1]))).collect();
    let mut guides: Vec<Guide> = map
        .edges
        .iter()
        .filter_map(|e| Some((map.node(&e.a)?.pos, map.node(&e.b)?.pos)))
        .map(|(a, b)| Guide::new(a, b, 36.0, 1.5))
        .collect();
    guides.extend(rivers.iter().map(|&(a, b)| Guide::new(a, b, 60.0, 1.0)));
    let ctx = Ctx {
        seed,
        theme: theme.clone(),
        grid: Grid::new(&points, origin, size, 160.0),
        nodes,
        rivers,
        guides,
        forests: map.areas.iter().filter(|a| a.kind == "forest").map(|a| (a.pos, a.radius)).collect(),
        parks: map.areas.iter().filter(|a| a.kind == "park").map(|a| (a.pos, a.radius)).collect(),
        landmarks: map.nodes.iter().filter_map(|n| Some((n.pos, n.landmark?.radius))).collect(),
    };

    let roads = rasterize_roads(map, origin, width, height);
    let to_map = |x: f32, y: f32| [origin[0] + x * TEXEL, origin[1] + y * TEXEL];
    let streets = StreetGrid::solve(width, height, |x, y| ctx.frame(to_map(x, y)));
    // Every texel's place in the street grid, and each block's centre.
    let mut lots = Vec::with_capacity(width * height);
    let mut uv = Vec::with_capacity(width * height);
    let mut centres: HashMap<(i64, i64), (f64, f64, u32)> = HashMap::new();
    for y in 0..height {
        for x in 0..width {
            let lot = streets.lot(x, y);
            let (u, v) = streets.at(x as f32 + 0.5, y as f32 + 0.5);
            uv.push([u, v]);
            let centre = centres.entry((lot.bx, lot.by)).or_default();
            centre.0 += x as f64 + 0.5;
            centre.1 += y as f64 + 0.5;
            centre.2 += 1;
            lots.push(lot);
        }
    }
    // Each block decides once, from its centre, so every block is whole.
    let plans: HashMap<(i64, i64), Plan> = centres
        .into_iter()
        .map(|(id, (x, y, n))| (id, ctx.plan(id, to_map((x / f64::from(n)) as f32, (y / f64::from(n)) as f32))))
        .collect();
    // How wild each field is on average: woods take whole fields, so
    // their edges follow the field pattern.
    let mut wild: HashMap<u64, (f32, u32)> = HashMap::new();
    for y in 0..height {
        for x in 0..width {
            let lot = lots[y * width + x];
            if !plans[&(lot.bx, lot.by)].built {
                let field = ctx.parcel(uv[y * width + x], &plans);
                let entry = wild.entry(field.id).or_default();
                entry.0 += ctx.wild(to_map(x as f32 + 0.5, y as f32 + 0.5));
                entry.1 += 1;
            }
        }
    }
    let land = Land { woods: wild.into_iter().map(|(id, (sum, n))| (id, sum / n as f32)).collect(), plans };
    let mut cells = Vec::with_capacity(width * height);
    // Which building each roof texel belongs to.
    let mut owners = vec![u32::MAX; width * height];
    let mut keys: HashMap<(i64, i64, u8), u32> = HashMap::new();
    let mut ids = vec![0u32; width * height];
    let mut under = Vec::with_capacity(width * height);
    let mut fields = Vec::new();
    let mut field_index: HashMap<u64, u32> = HashMap::new();
    for y in 0..height {
        for x in 0..width {
            let i = y * width + x;
            let lot = lots[i];
            let p = to_map(x as f32 + 0.5, y as f32 + 0.5);
            let mut texel = ctx.classify(p, roads[i], lot, uv[i], &land);
            if !theme.land.trees {
                // No trees: forests open up, parks become lawns.
                let clear = |cell: Cell| match cell {
                    Cell::Forest(v) => Cell::Meadow(v % 3),
                    Cell::Park(_) => Cell::Park(9),
                    cell => cell,
                };
                texel.cell = clear(texel.cell);
                if let Some(field) = &mut texel.field {
                    field.1 = clear(field.1);
                }
            }
            if let Some(key) = texel.building {
                let next = keys.len() as u32;
                owners[i] = *keys.entry(key).or_insert(next);
            }
            match texel.field {
                Some((id, ground, shape)) => {
                    ids[i] = 1 + *field_index.entry(id).or_insert_with(|| {
                        fields.push(shape);
                        fields.len() as u32 - 1
                    });
                    under.push(ground);
                }
                None => under.push(texel.cell),
            }
            cells.push(texel.cell);
        }
    }
    let barns: Vec<bool> = {
        let mut barns = vec![false; keys.len()];
        for (&(_, marker, part), &id) in &keys {
            barns[id as usize] = marker == FARM && part == 1;
        }
        barns
    };
    let terrain = Terrain { origin, texel: TEXEL, width, height, cells, theme: theme.clone() };
    let buildings = sites(&terrain, &owners, &barns, &streets, seed);
    (terrain, buildings, FieldLayer { lattice: streets.lattice(), ids, under, fields })
}

/// Where a building stands, before an architect builds it.
#[derive(Clone, Debug)]
pub(crate) struct Site {
    pub style: Style,
    /// World coordinates (y up): centre, unit axis along the long side,
    /// half length and width.
    pub centre: P,
    pub axis: P,
    pub half: P,
    pub eave: f32,
    pub level: u8,
    pub tone: u8,
    pub seed: u64,
    pub barn: bool,
}

/// One building per connected group of texels with the same owner (a road
/// can cut a building in two), lined up with the street grid there.
fn sites(terrain: &Terrain, owners: &[u32], barns: &[bool], streets: &StreetGrid, seed: u64) -> Vec<Site> {
    let (width, height) = (terrain.width, terrain.height);
    let mut seen = vec![false; owners.len()];
    let mut buildings = Vec::new();
    for start in 0..owners.len() {
        if seen[start] || owners[start] == u32::MAX {
            continue;
        }
        let owner = owners[start];
        let Cell::Roof { style, tone, level, .. } = terrain.cells[start] else {
            continue;
        };
        seen[start] = true;
        let mut group = vec![start];
        let mut cursor = 0;
        while cursor < group.len() {
            let i = group[cursor];
            cursor += 1;
            let (x, y) = (i % width, i / width);
            for (nx, ny) in [(x.wrapping_sub(1), y), (x + 1, y), (x, y.wrapping_sub(1)), (x, y + 1)] {
                if nx < width && ny < height {
                    let j = ny * width + nx;
                    if !seen[j] && owners[j] == owner && terrain.cells[j].is_roof() {
                        seen[j] = true;
                        group.push(j);
                    }
                }
            }
        }
        let texel = |i: usize| [(i % width) as f32 + 0.5, (i / width) as f32 + 0.5];
        let (sx, sy) = group.iter().map(|&i| texel(i)).fold((0.0, 0.0), |(a, b), p| (a + p[0], b + p[1]));
        let (cx, cy) = (sx / group.len() as f32, sy / group.len() as f32);
        // Across the streets of constant u: the grid's local direction.
        let (ul, _) = streets.at(cx - 1.0, cy);
        let (ur, _) = streets.at(cx + 1.0, cy);
        let (uu, _) = streets.at(cx, cy - 1.0);
        let (ud, _) = streets.at(cx, cy + 1.0);
        let axis = [ur - ul, ud - uu];
        let axis = if axis[0].hypot(axis[1]) > 1e-6 { axis } else { [1.0, 0.0] };
        let id = hash(seed ^ 0xB11D, owner as i64, start as i64);
        let eave = crate::height::instance_height(terrain.theme.spec(style), level, hash01(seed ^ 0xB11D, owner as i64, 0));
        let points: Vec<P> = group
            .iter()
            .map(|&i| {
                let [x, y] = texel(i);
                [terrain.origin[0] + x * terrain.texel, terrain.origin[1] + y * terrain.texel]
            })
            .collect();
        let (centre, axis, half) = crate::massing::rectangle_of(&points, axis, terrain.texel);
        buildings.push(Site { style, centre, axis, half, eave, level, tone: tone % 4, seed: id, barn: barns[owner as usize] });
    }
    buildings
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

/// What one block will be, decided at its centre.
/// Building keys of farmsteads: (field id, `FARM`, part).
const FARM: i64 = i64::MIN;

/// What classification needs beyond one texel: every block's plan and how
/// wild each field is.
struct Land {
    plans: HashMap<(i64, i64), Plan>,
    woods: HashMap<u64, f32>,
}

struct Plan {
    built: bool,
    /// Whose street pattern (detached layouts skip every second cross
    /// street).
    grid: Style,
    /// Whose buildings fill it.
    style: Style,
    intensity: f32,
    /// How far out in the country, 0 (by the town) to 1 (far from any
    /// place): fields grow and turn to pasture with it.
    remote: f32,
}

/// What the graph nodes around a point contribute.
struct Influence {
    /// How built-up the point is (0..1): the strongest node's falloff.
    density: f32,
    /// Summed falloff of every nearby node, per style (`style.0`).
    weights: Vec<f32>,
    /// Street grid style and rotation of the strongest node.
    grid: Style,
    angle: f32,
    /// A style that takes over here (the theme's `around`).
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
        for (i, weight) in self.weights.iter().enumerate() {
            left -= weight;
            if left < 0.0 {
                return Style(i as u8);
            }
        }
        self.grid
    }
}

impl Ctx {
    fn influence(&self, p: P) -> Influence {
        let mut influence = Influence {
            density: 0.0,
            weights: vec![0.0; self.theme.styles.len()],
            grid: self.theme.style(None),
            angle: 0.0,
            special: None,
        };
        for i in self.grid.near(p, 280.0) {
            let n = &self.nodes[i];
            let d2 = dist2(p, n.pos);
            let v = (-d2 / (2.0 * n.sigma * n.sigma)).exp();
            influence.weights[n.style.0 as usize] += v;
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

    /// The street grid the districts around `p` want: their rotations and
    /// block sizes, blended a little beyond the reach of their buildings so
    /// the grid turns gradually between districts but keeps each core's own.
    fn frame(&self, p: P) -> Frame {
        // A faint default keeps the field defined in open country.
        let (default_w, default_h) = lots::block_size(self.theme.spec(self.theme.style(None)));
        let mut total = 1e-6;
        let mut frame = Frame { angle: 0.0, width: default_w as f32 * total, height: default_h as f32 * total, stiffness: 0.0 };
        let mut strongest = 0.0f32;
        for i in self.grid.near(p, 640.0) {
            let n = &self.nodes[i];
            let reach = 1.3 * n.sigma;
            let v = (-dist2(p, n.pos) / (2.0 * reach * reach)).exp();
            let (w, h) = lots::block_size(self.theme.spec(n.style));
            total += v;
            strongest = strongest.max(v);
            frame.angle += v * n.angle;
            frame.width += v * w as f32;
            frame.height += v * h as f32;
        }
        let district = frame.angle / total;
        // Roads and rivers turn the grid to run along them. A grid looks the
        // same every quarter turn, so a guide asks for the rotation of its
        // own direction nearest the district's. Guides about 45° off the
        // grid are ambiguous; they fade out so the field stays continuous,
        // and stay diagonal boulevards.
        let (mut pull, mut turned) = (0.0f32, 0.0f32);
        for guide in &self.guides {
            let Some(weight) = guide.weight(p) else { continue };
            let quarter = std::f32::consts::FRAC_PI_2;
            let offset = guide.angle - district;
            let offset = offset - quarter * (offset / quarter).round();
            let weight = weight * (2.0 * offset).cos().powi(2);
            pull += weight;
            turned += weight * offset;
        }
        Frame {
            angle: district + turned / (total + pull),
            width: frame.width / total,
            height: frame.height / total,
            // Firm where one district dominates or a road runs, soft between
            // and outside.
            stiffness: 0.005 + strongest.powi(4) + pull.min(1.0),
        }
    }

    fn plan(&self, (bx, by): (i64, i64), centre: P) -> Plan {
        let seed = self.seed;
        let block = self.influence(centre);
        let density = self.noisy_density(&block, centre);
        if let Some(special) = block.special
            && density > 0.15
        {
            return Plan { built: true, grid: special, style: special, intensity: 1.0, remote: 0.0 };
        }
        let style = block.pick(hash01(seed ^ 41, bx, by));
        // A block borrowed from a neighbouring district is only as
        // intense as that district's influence here: no lone towers.
        let own = density.min(block.weights[style.0 as usize]);
        Plan {
            built: hash01(seed ^ 37, bx, by) < smoothstep(0.2, 0.46, density),
            grid: block.grid,
            style,
            intensity: smoothstep(0.2, 0.9, own),
            remote: smoothstep(60.0, 520.0, self.town_distance(centre)),
        }
    }

    /// Distance to the nearest place.
    fn town_distance(&self, p: P) -> f32 {
        self.nodes.iter().map(|n| dist2(p, n.pos)).fold(f32::MAX, f32::min).sqrt()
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

    /// The texel's cell and, for roofs, which building it belongs to.
    fn classify(&self, p: P, road: u8, lot: Lot, uv: [f32; 2], land: &Land) -> Texel {
        let seed = self.seed;
        let plan = &land.plans[&(lot.bx, lot.by)];
        let (x, y) = (lot.x, lot.y);
        let river = self.river_distance(p);
        if river < 7.0 {
            let cell = if road > 0 { Cell::Bridge } else { Cell::Water((hash(seed, x, y) % 3) as u8) };
            return cell.into();
        }
        let cell = match road {
            1 => Some(Cell::Street),
            2 => Some(Cell::Avenue),
            3 => Some(Cell::Tram),
            4 => Some(Cell::Rail { tie: (x + y) % 3 == 0 }),
            _ if river < 11.0 => Some(Cell::Bank),
            _ if self.landmarks.iter().any(|(c, r)| dist2(p, *c) < r * r) => Some(Cell::Plaza),
            _ if Self::in_area(&self.parks, p) > 0.0 => Some(Cell::Park(tree_variation(seed, x, y, 0.35))),
            _ => None,
        };
        if let Some(cell) = cell {
            return cell.into();
        }
        if plan.built {
            let theme = &self.theme;
            let (cell, part) =
                lots::block(seed, lot, theme.spec(plan.grid).layout, plan.style, theme.spec(plan.style), plan.intensity);
            return Texel { cell, building: part.map(|part| (lot.bx, lot.by, part)), field: None };
        }
        self.countryside(lot, uv, p, land)
    }

    /// How much the land wants to be forest: large-scale noise, forest
    /// areas from the city file, and river valleys (Luxembourg's are steep
    /// and wooded).
    fn wild(&self, p: P) -> f32 {
        let valley = 1.0 - smoothstep(70.0, 120.0, self.river_distance(p));
        fbm(self.seed ^ 7, p[0], p[1], 260.0) + Self::in_area(&self.forests, p) * 0.7 + valley * 0.3
    }

    /// The field holding `lot`.
    fn parcel(&self, [u, v]: [f32; 2], plans: &HashMap<(i64, i64), Plan>) -> Parcel {
        let remote_at = |c: [f32; 2]| plans.get(&(c[0].floor() as i64, c[1].floor() as i64)).map_or(1.0, |plan| plan.remote);
        parcel(self.seed, u, v, remote_at)
    }

    /// Farmland. Fields are parcels of the street grid's coordinates, so
    /// they line up with the roads and rivers nearby, split recursively
    /// along their long side (as in Vanegas et al. 2012) until they are
    /// small enough: small market gardens by the town, large fields and
    /// pasture far out (von Thünen's rings). Woods take whole fields, so
    /// their edges follow hedges; dirt tracks run between the large
    /// squares; hedgerows with the odd tree run along field edges, and a
    /// few fields have a farmstead in their corner.
    fn countryside(&self, lot: Lot, uv: [f32; 2], p: P, land: &Land) -> Texel {
        let seed = self.seed;
        let (x, y) = (lot.x, lot.y);
        let tree = Cell::Forest(tree_variation(seed, x, y, 1.0));
        let field = self.parcel(uv, &land.plans);
        let roll = |salt: i64| hash01(field.id, salt, 0);
        let [u0, v0, u1, v1] = field.rect;
        let [u, v] = uv;
        // Texels from the field's top and left edges, and its size.
        let (du, dv) = ((u - u0) * lot.w as f32, (v - v0) * lot.h as f32);
        let size = ((u1 - u0) * lot.w as f32, (v1 - v0) * lot.h as f32);
        // Tracks along some edges of the large squares.
        let [sx, sy] = field.square;
        let farmland = self.theme.land.farmland;
        let track_u = farmland && u0 == sx as f32 * SQUARE && hash01(seed ^ 0x7AC, sx, sy) < 0.45;
        let track_v = farmland && v0 == sy as f32 * SQUARE && hash01(seed ^ 0x7AD, sx, sy) < 0.45;
        let mut shape = FieldShape { rect: field.rect, flags: 0, period: 0.0 };
        shape.flags |= if track_u { FieldShape::TRACK_U } else { 0 } | if track_v { FieldShape::TRACK_V } else { 0 };
        let wild = self.wild(p);
        let woods = land.woods.get(&field.id).copied().unwrap_or(wild);
        // Woods take whole fields: their edges are field edges.
        let wooded = woods > 0.66 || roll(2) < 0.03 + 0.08 * field.remote;
        let hedged = farmland && !wooded && roll(1) < 0.8 - 0.35 * field.remote;
        if hedged {
            shape.flags |= FieldShape::HEDGE;
        }
        let pasture = match field.remote {
            r if r < 0.25 => 0.25,
            r if r < 0.6 => 0.35,
            _ => 0.55,
        };
        // The field's plain ground here, and what the texel shows.
        let plain = if wooded {
            tree
        } else if !farmland || roll(4) < pasture {
            Cell::Meadow((hash(seed, x, y) % 3) as u8)
        } else {
            // Furrows run along the field; market gardens are finer.
            let spacing = if field.remote < 0.25 { 2 } else { 3 };
            shape.period = spacing as f32 * TEXEL;
            shape.flags |= FieldShape::FURROWS | if size.0 >= size.1 { FieldShape::FURROWS_ALONG_U } else { 0 };
            Cell::Field { crop: (roll(5) * 4.0) as u8 % 4, stripe: false }
        };
        let farm_style = self.theme.land.farmstead.as_ref().and_then(|farm| self.theme.style_named(&farm.style));
        let farm = farmland && farm_style.is_some() && !wooded && field.remote > 0.2 && size.0 >= 18.0 && size.1 >= 14.0 && roll(6) < 0.2;
        if farm {
            shape.flags |= FieldShape::FARM;
        }
        let drawn = |cell: Cell| Texel { cell, building: None, field: Some((field.id, plain, shape)) };
        if (du < 1.0 && track_u) || (dv < 1.0 && track_v) {
            return drawn(Cell::Track);
        }
        if wooded {
            return drawn(tree);
        }
        if hedged && (du < 1.0 || dv < 1.0) {
            return drawn(if hash01(seed ^ 53, x, y) < 0.12 { tree } else { Cell::Hedge });
        }
        if let Some(style) = farm_style.filter(|_| farm)
            && let Some((cell, building)) = farmstead(seed, field.id, style, du, dv)
        {
            return Texel { cell, building, field: Some((field.id, plain, shape)) };
        }
        match plain {
            Cell::Field { crop, .. } => {
                let across = if size.0 >= size.1 { dv } else { du } as i64;
                let spacing = (shape.period / TEXEL) as i64;
                drawn(Cell::Field { crop, stripe: across % spacing == 0 })
            }
            cell => drawn(cell),
        }
    }
}

/// A farmhouse, a barn and a shed around a yard, in the corner of field
/// `id`. `du`, `dv` are texels from the field's top-left corner.
fn farmstead(seed: u64, id: u64, style: Style, du: f32, dv: f32) -> Option<(Cell, Option<(i64, i64, u8)>)> {
    let (du, dv) = (du as i64, dv as i64);
    if !(2..15).contains(&du) || !(2..12).contains(&dv) {
        return None;
    }
    let tone = (id % 4) as u8;
    let buildings = [(0, (3, 3, 6, 7)), (1, (8, 3, 14, 8)), (2, (3, 9, 7, 11))];
    for (part, (x0, y0, x1, y1)) in buildings {
        if (x0..x1).contains(&du) && (y0..y1).contains(&dv) {
            let shade = if du == x1 - 1 || dv == y1 - 1 {
                crate::cell::Shade::Dark
            } else if du == x0 || dv == y0 {
                crate::cell::Shade::Light
            } else {
                crate::cell::Shade::Flat
            };
            let roof = Cell::Roof { style, shade, tone: (tone + part) % 4, level: 4 };
            return Some((roof, Some((id as i64, FARM, part))));
        }
    }
    if du >= 12 && dv >= 9 {
        // A few trees by the yard.
        return Some((Cell::Forest(tree_variation(seed, du, dv, 1.0)), None));
    }
    Some((Cell::Yard, None))
}

/// A field: its own hash and its extent in street-grid coordinates.
struct Parcel {
    id: u64,
    rect: [f32; 4],
    remote: f32,
    /// The large square it was split from.
    square: [i64; 2],
}

/// Fields are split from squares of this many blocks.
const SQUARE: f32 = 8.0;

/// The field containing grid point (`u`, `v`): squares of 8 x 8 blocks,
/// halved along their long side at a random point until no longer than the
/// size wanted at their centre.
fn parcel(seed: u64, u: f32, v: f32, remote: impl Fn([f32; 2]) -> f32) -> Parcel {
    let (sx, sy) = ((u / SQUARE).floor(), (v / SQUARE).floor());
    let mut rect = [sx * SQUARE, sy * SQUARE, (sx + 1.0) * SQUARE, (sy + 1.0) * SQUARE];
    let mut id = hash(seed ^ 0xF1E1D, sx as i64, sy as i64);
    let mut far = 1.0;
    for _ in 0..10 {
        far = remote([(rect[0] + rect[2]) * 0.5, (rect[1] + rect[3]) * 0.5]);
        // Blocks are about 33 map units: fields from ~50 to ~200 units.
        let wanted = 1.5 + 4.5 * far;
        let (wu, wv) = (rect[2] - rect[0], rect[3] - rect[1]);
        if wu.max(wv) <= wanted {
            break;
        }
        let t = 0.3 + 0.4 * hash01(id, 1, 0);
        let side = if wu >= wv {
            let cut = rect[0] + wu * t;
            if u < cut { rect[2] = cut; 0 } else { rect[0] = cut; 1 }
        } else {
            let cut = rect[1] + wv * t;
            if v < cut { rect[3] = cut; 0 } else { rect[1] = cut; 1 }
        };
        id = hash(id, side, 7);
    }
    Parcel { id, rect, remote: far, square: [sx as i64, sy as i64] }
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

