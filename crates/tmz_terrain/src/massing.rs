//! Buildings as shapes instead of texel blobs.
//!
//! The lot code marks which texels belong to which building. Each building
//! is rebuilt here as a rectangle lined up with its street (an oriented
//! bounding box, as in Vanegas et al., *Procedural Generation of Parcels in
//! Urban Modeling*, 2012), then given a mass, a roof and a facade by a small
//! split grammar per style, in the spirit of Wonka et al., *Instant
//! Architecture* (2003) and Müller et al., *Procedural Modeling of
//! Buildings* (2006):
//!
//! - mass: one box, or podium + setback shaft + crown for towers;
//! - roof: gabled, hipped (the straight skeleton of a rectangle, Kelly and
//!   Wonka 2011) or flat with a parapet;
//! - facade: split into floors, then window bays.
//!
//! Walls get their own materials (plaster, brick, stone, glass), separate
//! from the roof colour.

use crate::cell::Style;
use crate::footprint::BuildingFootprint;
use crate::noise::hash01;

type P = [f32; 2];
type V = [f32; 3];

/// Palette entries after the roof colours and the road gray; see
/// [`crate::baked::building_palette`].
pub(crate) const WALL_PALETTE: u8 = 57;
pub(crate) const WALLS: usize = 9;
pub(crate) const WINDOW_PALETTE: u8 = WALL_PALETTE + WALLS as u8;

/// Wall materials, in palette order.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Wall {
    Cream,
    White,
    Ochre,
    Rose,
    Brick,
    Sandstone,
    Concrete,
    Glass,
    /// Dark red-brown boards, for barns.
    Timber,
}

impl Wall {
    pub(crate) const COLORS: [[u8; 3]; WALLS] = [
        [226, 214, 188],
        [232, 230, 222],
        [214, 178, 118],
        [212, 168, 150],
        [158, 84, 62],
        [196, 176, 140],
        [150, 150, 146],
        [96, 122, 140],
        [118, 64, 50],
    ];

    fn palette(self) -> u8 {
        WALL_PALETTE + self as u8
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Roof {
    /// Parapet height.
    Flat(f32),
    /// Rise of the ridge above the eaves.
    Gable(f32),
    Hip(f32),
}

/// A building as a rectangle: `centre`, unit `axis` along its length and
/// `half` sizes along and across it, all in world coordinates (x east,
/// y north). `eave` is the height of the walls above `base`.
#[derive(Clone, Debug)]
pub(crate) struct Massing {
    pub centre: P,
    pub axis: P,
    pub half: P,
    pub eave: f32,
    pub roof: Roof,
    pub style: Style,
    /// Roof palette entry.
    pub palette: u8,
    pub wall: Wall,
    /// Towers: storeys of full-footprint podium below a narrower shaft.
    pub podium: f32,
    pub seed: u64,
    /// No windows, timber walls.
    pub barn: bool,
}

const FLOOR: f32 = 3.0;

impl Massing {
    /// The building on a group of texel centres (map coordinates, y down),
    /// lined up with `axis` (map coordinates), `texel` units each.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new(
        texels: &[P],
        axis: P,
        texel: f32,
        style: Style,
        tone: u8,
        eave: f32,
        seed: u64,
    ) -> Self {
        // To world coordinates: y up.
        let axis = normalize([axis[0], -axis[1]]);
        let across = [-axis[1], axis[0]];
        let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
        for p in texels {
            let p = [p[0], -p[1]];
            let t = [dot(p, axis), dot(p, across)];
            for k in 0..2 {
                lo[k] = lo[k].min(t[k]);
                hi[k] = hi[k].max(t[k]);
            }
        }
        // Texel centres span one texel less than the texels; keep a little
        // setback from the street.
        let pad = texel * 0.5 - 0.35;
        let half = [(hi[0] - lo[0]) * 0.5 + pad, (hi[1] - lo[1]) * 0.5 + pad];
        let mid = [(hi[0] + lo[0]) * 0.5, (hi[1] + lo[1]) * 0.5];
        let centre = [axis[0] * mid[0] + across[0] * mid[1], axis[1] * mid[0] + across[1] * mid[1]];
        // The length runs along the long side; roofs ridge along it.
        let (axis, half) = if half[0] >= half[1] { (axis, half) } else { (across, [half[1], half[0]]) };
        let roll = |salt: u64| hash01(seed ^ salt, 0, 0);
        let wall = {
            use Wall::*;
            let choices: &[Wall] = match style {
                Style::OldTown => &[Cream, Ochre, Rose, White, Cream, Sandstone],
                Style::Urban => &[Sandstone, Cream, White, Brick, Concrete, Ochre],
                Style::Suburb => &[White, Cream, Brick, Sandstone],
                Style::Village => &[Cream, White, Sandstone, Brick],
                Style::Towers => &[Glass, Glass, Concrete],
                Style::Campus => &[Brick, Concrete, Sandstone],
                Style::Ruin => &[Concrete],
            };
            choices[(roll(1) * choices.len() as f32) as usize % choices.len()]
        };
        let width = half[1] * 2.0;
        let pitch = |lo: f32, hi: f32| (lo + (hi - lo) * roll(2)).to_radians().tan();
        let pitched = |p: f32| (width * 0.5 * p).min(9.0);
        let roof = match style {
            _ if width < 3.5 => Roof::Flat(0.5),
            Style::Towers => Roof::Flat(1.2),
            Style::Ruin => Roof::Flat(0.0),
            Style::OldTown if roll(3) < 0.75 => Roof::Gable(pitched(pitch(45.0, 55.0))),
            Style::OldTown => Roof::Hip(pitched(pitch(40.0, 50.0))),
            Style::Urban if roll(3) < 0.3 => Roof::Flat(0.8),
            Style::Urban => Roof::Hip(pitched(pitch(30.0, 40.0))),
            Style::Campus if roll(3) < 0.5 => Roof::Flat(0.8),
            Style::Campus => Roof::Hip(pitched(pitch(18.0, 25.0))),
            Style::Suburb | Style::Village if roll(3) < 0.6 => Roof::Gable(pitched(pitch(32.0, 42.0))),
            Style::Suburb | Style::Village => Roof::Hip(pitched(pitch(28.0, 38.0))),
        };
        let podium = if style == Style::Towers && half[1] > 5.0 && eave > 20.0 {
            (2.0 + (roll(4) * 2.0).floor()) * FLOOR
        } else {
            0.0
        };
        // Whole storeys, so window rows line up with the eaves.
        let eave = (eave / FLOOR).round().max(1.0) * FLOOR;
        let palette = (style as u8 * 4 + tone % 4) * 2;
        Massing { centre, axis, half, eave, roof, style, palette, wall, podium, seed, barn: false }
    }

    /// A barn: low timber walls under a big gabled roof.
    pub(crate) fn barn(self) -> Self {
        let pitch = (28.0f32 + 8.0 * hash01(self.seed ^ 5, 0, 0)).to_radians().tan();
        Massing {
            wall: Wall::Timber,
            roof: Roof::Gable((self.half[1] * pitch).min(9.0)),
            eave: FLOOR * 1.5,
            barn: true,
            ..self
        }
    }

    /// Height of the highest point above the base.
    pub(crate) fn top(&self) -> f32 {
        self.eave
            + match self.roof {
                Roof::Flat(parapet) => parapet + if self.podium > 0.0 { 3.0 } else { 0.0 },
                Roof::Gable(rise) | Roof::Hip(rise) => rise,
            }
    }

    /// The footprint as a ring in map coordinates (y down, clockwise), for
    /// planting trees around it and the navigation plane.
    pub(crate) fn footprint(&self, sample: usize) -> BuildingFootprint {
        let ring = self.corners(0.0).map(|[x, y]| [x, -y]).to_vec();
        BuildingFootprint { rings: vec![ring], height: self.top(), sample }
    }

    /// Corners counterclockwise (world), shrunk by `inset`.
    fn corners(&self, inset: f32) -> [P; 4] {
        let (a, b) = (self.half[0] - inset, self.half[1] - inset);
        let across = [-self.axis[1], self.axis[0]];
        let at = |s: f32, t: f32| {
            [
                self.centre[0] + self.axis[0] * s + across[0] * t,
                self.centre[1] + self.axis[1] * s + across[1] * t,
            ]
        };
        [at(-a, -b), at(a, -b), at(a, b), at(-a, b)]
    }

    /// Triangles in world coordinates with flat normals and palette entries.
    /// `ground` is the terrain height at a world point; the building stands
    /// on the highest of its corners.
    pub(crate) fn mesh(&self, ground: &impl Fn(P) -> f32, out: &mut Vec<(V, V, u8)>) {
        let corners = self.corners(0.0);
        let base = corners.iter().map(|&p| ground(p)).fold(f32::MIN, f32::max);
        let floor_of = |p: P| ground(p) - 0.2;
        let roof_z = base + self.eave;
        let shaft = if self.podium > 0.0 {
            let inset = (self.half[1] * 0.18).clamp(1.5, 4.0);
            let podium_top = base + self.podium;
            self.walls(&corners, &|p| floor_of(p), podium_top, out);
            let ring = corners.map(|p| [p[0], p[1], podium_top]);
            face(out, &ring, [0.0, 0.0, 1.0], self.palette + 1);
            let shaft = self.corners(inset);
            self.walls(&shaft, &|_| podium_top, roof_z, out);
            shaft
        } else {
            self.walls(&corners, &floor_of, roof_z, out);
            corners
        };
        match self.roof {
            Roof::Flat(parapet) => {
                let top = roof_z + parapet;
                if parapet > 0.0 {
                    // A parapet rim around a slightly sunken roof.
                    self.band(&shaft, roof_z, top, self.wall.palette(), out);
                    let inner = shrink(&shaft, 0.4);
                    self.band_inside(&inner, roof_z, top, out);
                    face(out, &inner.map(|p| [p[0], p[1], roof_z + 0.05]), [0.0, 0.0, 1.0], self.palette);
                    let mut rim = |a: P, b: P, c: P, d: P| {
                        face(out, &[[a[0], a[1], top], [b[0], b[1], top], [c[0], c[1], top], [d[0], d[1], top]], [0.0, 0.0, 1.0], self.palette + 1)
                    };
                    for i in 0..4 {
                        let j = (i + 1) % 4;
                        rim(shaft[i], shaft[j], inner[j], inner[i]);
                    }
                } else {
                    face(out, &shaft.map(|p| [p[0], p[1], roof_z]), [0.0, 0.0, 1.0], self.palette);
                }
                if self.podium > 0.0 {
                    // Plant room on top: a small box set back from the edges.
                    let crown = Massing {
                        half: [self.half[0] * 0.35, self.half[1] * 0.4],
                        ..self.clone()
                    }
                    .corners(0.0);
                    self.walls(&crown, &|_| top, top + 3.0, out);
                    face(out, &crown.map(|p| [p[0], p[1], top + 3.0]), [0.0, 0.0, 1.0], self.palette + 1);
                }
            }
            Roof::Gable(rise) | Roof::Hip(rise) => {
                // Eaves overhang the walls and drop along the pitch.
                let overhang = 0.45;
                let slope = rise / self.half[1];
                let eaves = shrink(&shaft, -overhang);
                let low = roof_z - overhang * slope;
                let ridge_half = match self.roof {
                    Roof::Gable(_) => self.half[0] + overhang,
                    // A hipped roof is a rectangle's straight skeleton: the
                    // ridge stops half a width short of each end.
                    _ => (self.half[0] - self.half[1]).max(0.0),
                };
                let ridge = [
                    [self.centre[0] - self.axis[0] * ridge_half, self.centre[1] - self.axis[1] * ridge_half, roof_z + rise],
                    [self.centre[0] + self.axis[0] * ridge_half, self.centre[1] + self.axis[1] * ridge_half, roof_z + rise],
                ];
                let e = eaves.map(|p| [p[0], p[1], low]);
                let centre = [self.centre[0], self.centre[1], roof_z];
                // Slopes on the long sides (corners 0-1 and 2-3).
                face(out, &[e[0], e[1], ridge[1], ridge[0]], outward(&[e[0], e[1]], centre), self.palette);
                face(out, &[e[2], e[3], ridge[0], ridge[1]], outward(&[e[2], e[3]], centre), self.palette);
                if let Roof::Gable(_) = self.roof {
                    // Gable walls up to the ridge, and the roof's end edges.
                    let w = shaft.map(|p| [p[0], p[1], roof_z]);
                    let r = |s: f32| [self.centre[0] + self.axis[0] * s, self.centre[1] + self.axis[1] * s, roof_z + rise];
                    face(out, &[w[3], w[0], r(-self.half[0])], outward(&[w[3], w[0]], centre), self.wall.palette());
                    face(out, &[w[1], w[2], r(self.half[0])], outward(&[w[1], w[2]], centre), self.wall.palette());
                } else {
                    face(out, &[e[1], e[2], ridge[1]], outward(&[e[1], e[2]], centre), self.palette);
                    face(out, &[e[3], e[0], ridge[0]], outward(&[e[3], e[0]], centre), self.palette);
                }
            }
        }
    }

    /// Four walls from `bottom(corner)` up to `top`, with windows.
    fn walls(&self, ring: &[P; 4], bottom: &dyn Fn(P) -> f32, top: f32, out: &mut Vec<(V, V, u8)>) {
        let palette = self.wall.palette();
        let centre = [self.centre[0], self.centre[1], top];
        for i in 0..4 {
            let (a, b) = (ring[i], ring[(i + 1) % 4]);
            let quad = [[a[0], a[1], bottom(a)], [b[0], b[1], bottom(b)], [b[0], b[1], top], [a[0], a[1], top]];
            let normal = outward(&[quad[0], quad[1]], centre);
            face(out, &quad, normal, palette);
            self.windows(a, b, bottom(a).max(bottom(b)), top, normal, i, out);
        }
    }

    /// The facade split: floors, then bays, each bay one window.
    #[allow(clippy::too_many_arguments)]
    fn windows(&self, a: P, b: P, bottom: f32, top: f32, normal: V, side: usize, out: &mut Vec<(V, V, u8)>) {
        if self.barn {
            return;
        }
        let length = (b[0] - a[0]).hypot(b[1] - a[1]);
        let along = [(b[0] - a[0]) / length, (b[1] - a[1]) / length];
        let floors = ((top - bottom - 0.6) / FLOOR).floor() as i32;
        let lift = 0.06;
        let at = |s: f32, z: f32| [a[0] + along[0] * s + normal[0] * lift, a[1] + along[1] * s + normal[1] * lift, z];
        let pane = |out: &mut Vec<(V, V, u8)>, s0: f32, s1: f32, z0: f32, z1: f32| {
            face(out, &[at(s0, z0), at(s1, z0), at(s1, z1), at(s0, z1)], normal, WINDOW_PALETTE);
        };
        if self.wall == Wall::Glass || self.style == Style::Towers {
            // Curtain walls: a band of glass per storey.
            if length < 2.0 {
                return;
            }
            for f in 0..floors {
                let z = bottom + f as f32 * FLOOR;
                pane(out, 0.5, length - 0.5, z + 1.0, z + 2.3);
            }
            return;
        }
        let bay = match self.style {
            Style::OldTown => 2.6,
            Style::Suburb | Style::Village => 3.2,
            _ => 3.0,
        };
        let bays = ((length - 0.8) / bay).floor() as i32;
        if bays < 1 {
            return;
        }
        let margin = (length - bays as f32 * bay) * 0.5;
        let shops = matches!(self.style, Style::Urban | Style::OldTown) && floors >= 3;
        for f in 0..floors {
            let z = bottom + f as f32 * FLOOR;
            for k in 0..bays {
                // Some bays of small houses stay blank.
                if matches!(self.style, Style::Suburb | Style::Village)
                    && hash01(self.seed ^ 77, (side as i64) * 64 + i64::from(k), i64::from(f)) < 0.3
                {
                    continue;
                }
                let s = margin + k as f32 * bay;
                if f == 0 && shops {
                    // Shop fronts: wide and tall on the ground floor.
                    pane(out, s + 0.3, s + bay - 0.3, z + 0.3, z + 2.5);
                } else {
                    let w = bay * 0.22;
                    pane(out, s + bay * 0.5 - w, s + bay * 0.5 + w, z + 0.9, z + 2.4);
                }
            }
        }
    }

    /// A vertical band around `ring` facing out, from `z0` to `z1`.
    fn band(&self, ring: &[P; 4], z0: f32, z1: f32, palette: u8, out: &mut Vec<(V, V, u8)>) {
        let centre = [self.centre[0], self.centre[1], z0];
        for i in 0..4 {
            let (a, b) = (ring[i], ring[(i + 1) % 4]);
            let quad = [[a[0], a[1], z0], [b[0], b[1], z0], [b[0], b[1], z1], [a[0], a[1], z1]];
            face(out, &quad, outward(&[quad[0], quad[1]], centre), palette);
        }
    }

    /// The inner face of a parapet, facing the roof.
    fn band_inside(&self, ring: &[P; 4], z0: f32, z1: f32, out: &mut Vec<(V, V, u8)>) {
        let centre = [self.centre[0], self.centre[1], z0];
        for i in 0..4 {
            let (a, b) = (ring[i], ring[(i + 1) % 4]);
            let quad = [[a[0], a[1], z0], [b[0], b[1], z0], [b[0], b[1], z1], [a[0], a[1], z1]];
            let n = outward(&[quad[0], quad[1]], centre);
            face(out, &quad, [-n[0], -n[1], 0.0], self.palette + 1);
        }
    }
}

/// A convex planar polygon as a fan, wound to face `hint`.
fn face(out: &mut Vec<(V, V, u8)>, points: &[V], hint: V, palette: u8) {
    // Newell's method: robust for any planar polygon.
    let mut n = [0.0f32; 3];
    for i in 0..points.len() {
        let (a, b) = (points[i], points[(i + 1) % points.len()]);
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    let length = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
    if length <= f32::EPSILON {
        return;
    }
    let mut n = n.map(|c| c / length);
    let flip = n[0] * hint[0] + n[1] * hint[1] + n[2] * hint[2] < 0.0;
    if flip {
        n = n.map(|c| -c);
    }
    for i in 1..points.len() - 1 {
        let tri = [points[0], points[i], points[i + 1]];
        let (u, v) = (sub(tri[1], tri[0]), sub(tri[2], tri[0]));
        let cross = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
        if cross.iter().map(|c| c * c).sum::<f32>() < 1e-8 {
            continue; // A hipped roof's end slope on a square: no ridge.
        }
        let order = if flip { [0, 2, 1] } else { [0, 1, 2] };
        for k in order {
            out.push((tri[k], n, palette));
        }
    }
}

/// Horizontal direction from `centre` to the middle of an edge, tilted up
/// a little so roof slopes face the sky.
fn outward(edge: &[V; 2], centre: V) -> V {
    let mid = [(edge[0][0] + edge[1][0]) * 0.5, (edge[0][1] + edge[1][1]) * 0.5];
    [mid[0] - centre[0], mid[1] - centre[1], 0.01]
}

fn shrink(ring: &[P; 4], inset: f32) -> [P; 4] {
    let c = [
        ring.iter().map(|p| p[0]).sum::<f32>() / 4.0,
        ring.iter().map(|p| p[1]).sum::<f32>() / 4.0,
    ];
    // Move each corner along both of its edges' inward normals.
    std::array::from_fn(|i| {
        let p = ring[i];
        let prev = ring[(i + 3) % 4];
        let next = ring[(i + 1) % 4];
        let inward = |a: P, b: P| {
            let d = normalize([b[0] - a[0], b[1] - a[1]]);
            let n = [-d[1], d[0]];
            let m = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
            if dot(n, [c[0] - m[0], c[1] - m[1]]) >= 0.0 { n } else { [-n[0], -n[1]] }
        };
        let (n1, n2) = (inward(prev, p), inward(p, next));
        [p[0] + (n1[0] + n2[0]) * inset, p[1] + (n1[1] + n2[1]) * inset]
    })
}

fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn dot(a: P, b: P) -> f32 {
    a[0] * b[0] + a[1] * b[1]
}

fn normalize(p: P) -> P {
    let l = p[0].hypot(p[1]).max(f32::EPSILON);
    [p[0] / l, p[1] / l]
}

#[cfg(test)]
mod tests {
    use super::*;

    fn house(style: Style, seed: u64) -> Massing {
        let texels: Vec<P> = (0..3).flat_map(|x| (0..4).map(move |y| [x as f32 * 3.0, y as f32 * 3.0])).collect();
        Massing::new(&texels, [1.0, 0.0], 3.0, style, 1, 6.0, seed)
    }

    #[test]
    fn footprint_matches_the_texels_and_runs_along_the_long_side() {
        let m = house(Style::Suburb, 1);
        // 3 x 4 texels of 3 units, less the setback.
        assert!((m.half[0] - (6.0 - 0.35)).abs() < 1e-4, "{:?}", m.half);
        assert!((m.half[1] - (4.5 - 0.35)).abs() < 1e-4, "{:?}", m.half);
        assert!(m.axis[0].abs() < 1e-6 && (m.axis[1].abs() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn every_face_points_away_from_the_building() {
        for (style, seed) in [(Style::Suburb, 1), (Style::Suburb, 9), (Style::OldTown, 3), (Style::Urban, 5), (Style::Towers, 2)] {
            let mut m = house(style, seed);
            if style == Style::Towers {
                m.half = [14.0, 9.0];
                m.eave = 45.0;
                m.podium = 6.0;
            }
            let mut out = Vec::new();
            m.mesh(&|_| 0.0, &mut out);
            assert!(!out.is_empty());
            for tri in out.chunks_exact(3) {
                let [a, b, c] = [tri[0].0, tri[1].0, tri[2].0];
                let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
                let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
                let stored = tri[0].1;
                // Counterclockwise from outside: the winding agrees with the normal.
                assert!(n[0] * stored[0] + n[1] * stored[1] + n[2] * stored[2] > 0.0, "{style:?}");
            }
        }
    }

    #[test]
    fn roofs_cover_the_walls() {
        let m = house(Style::OldTown, 3);
        let mut out = Vec::new();
        m.mesh(&|_| 0.0, &mut out);
        let top = out.iter().map(|v| v.0[2]).fold(f32::MIN, f32::max);
        assert!((top - m.top()).abs() < 1e-3, "top {top}, expected {}", m.top());
        assert!(top > m.eave);
    }
}
