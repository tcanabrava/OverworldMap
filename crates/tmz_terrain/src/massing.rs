//! The built-in buildings.
//!
//! The lot code marks which texels belong to which building. Each building
//! is rebuilt here as a rectangle lined up with its street (an oriented
//! bounding box, as in Vanegas et al., *Procedural Generation of Parcels in
//! Urban Modeling*, 2012), then given a mass, a roof and a facade by a small
//! split grammar driven by its [`StyleSpec`], in the spirit of Wonka et al.,
//! *Instant Architecture* (2003) and Müller et al., *Procedural Modeling of
//! Buildings* (2006):
//!
//! - mass: one box, or podium + setback shaft + plant room for tall
//!   podium styles;
//! - roof: gabled, hipped (the straight skeleton of a rectangle, Kelly and
//!   Wonka 2011) or flat with a parapet;
//! - facade: split into floors, then window bays.

use crate::architect::{Builder, BuildingLot, Paint};
use crate::cell::Style;
use crate::noise::hash01;
use crate::theme::{Rgb, RoofKind, Windows, WindowKind};

type P = [f32; 2];
type V = [f32; 3];

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Roof {
    /// Parapet height.
    Flat(f32),
    /// Rise of the ridge above the eaves.
    Gable(f32),
    Hip(f32),
}

/// The rectangle of a group of texel centres (map coordinates, y down),
/// lined up with `axis` (map coordinates), `texel` units each: centre, unit
/// axis along the long side, and half sizes, in world coordinates (y up).
pub(crate) fn rectangle_of(texels: &[P], axis: P, texel: f32) -> (P, P, P) {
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
    if half[0] >= half[1] { (centre, axis, half) } else { (centre, across, [half[1], half[0]]) }
}

/// A built-in building: its lot and the choices the style made for it.
#[derive(Clone, Debug)]
pub(crate) struct Massing {
    pub centre: P,
    pub axis: P,
    pub half: P,
    pub base: f32,
    pub eave: f32,
    pub roof: Roof,
    pub style: Style,
    pub tone: u8,
    pub wall: Rgb,
    pub windows: Windows,
    /// Storeys of full-footprint podium below a narrower shaft.
    pub podium: f32,
    pub seed: u64,
    /// No windows.
    pub barn: bool,
}

pub(crate) const FLOOR: f32 = 3.0;

impl Massing {
    /// The style's choices for `lot`.
    pub(crate) fn design(lot: &BuildingLot) -> Self {
        let spec = lot.spec;
        let (half, eave, seed) = (lot.half, lot.eave, lot.seed);
        let roll = |salt: u64| hash01(seed ^ salt, 0, 0);
        let wall = spec.walls[(roll(1) * spec.walls.len() as f32) as usize % spec.walls.len()];
        let width = half[1] * 2.0;
        let pitch = |range: [f32; 2]| (range[0] + (range[1] - range[0]) * roll(2)).to_radians().tan();
        let pitched = |p: f32| (width * 0.5 * p).min(9.0);
        let roof = if width < 3.5 {
            Roof::Flat(0.5)
        } else {
            let total: f32 = spec.roofs.iter().map(|r| r.weight.max(0.0)).sum::<f32>().max(f32::EPSILON);
            let pick = roll(3);
            let mut acc = 0.0;
            let choice = spec
                .roofs
                .iter()
                .find(|r| {
                    acc += r.weight.max(0.0) / total;
                    pick < acc
                })
                .unwrap_or(&spec.roofs[spec.roofs.len() - 1]);
            match choice.kind {
                RoofKind::Flat => Roof::Flat(choice.parapet.max(0.0)),
                RoofKind::Gable => Roof::Gable(pitched(pitch(choice.pitch))),
                RoofKind::Hip => Roof::Hip(pitched(pitch(choice.pitch))),
            }
        };
        let podium = if spec.podium && half[1] > 5.0 && eave > 20.0 {
            (2.0 + (roll(4) * 2.0).floor()) * FLOOR
        } else {
            0.0
        };
        let massing = Massing {
            centre: lot.centre,
            axis: lot.axis,
            half,
            base: lot.base,
            // Whole storeys, so window rows line up with the eaves.
            eave: (eave / FLOOR).round().max(1.0) * FLOOR,
            roof,
            style: lot.style,
            tone: lot.tone,
            wall,
            windows: spec.windows.clone(),
            podium,
            seed,
            barn: false,
        };
        match lot.barn {
            Some(timber) => massing.barn(timber),
            None => massing,
        }
    }

    /// A barn: low walls of `timber` under a big gabled roof.
    fn barn(self, timber: Rgb) -> Self {
        let pitch = (28.0f32 + 8.0 * hash01(self.seed ^ 5, 0, 0)).to_radians().tan();
        Massing {
            wall: timber,
            roof: Roof::Gable((self.half[1] * pitch).min(9.0)),
            eave: FLOOR * 1.5,
            barn: true,
            ..self
        }
    }

    fn roof_paint(&self, dark: bool) -> Paint {
        Paint::Roof { style: self.style, tone: self.tone, dark }
    }

    fn wall_paint(&self) -> Paint {
        Paint::Color(self.wall)
    }

    /// Corners counterclockwise (world), shrunk by `inset`.
    fn corners(&self, inset: f32) -> [P; 4] {
        crate::architect::rectangle(self.centre, self.axis, [self.half[0] - inset, self.half[1] - inset])
    }

    /// Triangles in world coordinates with flat normals.
    pub(crate) fn mesh(&self, out: &mut Builder) {
        let corners = self.corners(0.0);
        let base = self.base;
        let floor_of = |_: P| base - 0.2;
        let roof_z = base + self.eave;
        let shaft = if self.podium > 0.0 {
            let inset = (self.half[1] * 0.18).clamp(1.5, 4.0);
            let podium_top = base + self.podium;
            self.walls(&corners, &|p| floor_of(p), podium_top, out);
            let ring = corners.map(|p| [p[0], p[1], podium_top]);
            face(out, &ring, [0.0, 0.0, 1.0], self.roof_paint(true));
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
                    self.band(&shaft, roof_z, top, self.wall_paint(), out);
                    let inner = shrink(&shaft, 0.4);
                    self.band_inside(&inner, roof_z, top, out);
                    face(out, &inner.map(|p| [p[0], p[1], roof_z + 0.05]), [0.0, 0.0, 1.0], self.roof_paint(false));
                    let edge = self.roof_paint(true);
                    let mut rim = |a: P, b: P, c: P, d: P| {
                        face(out, &[[a[0], a[1], top], [b[0], b[1], top], [c[0], c[1], top], [d[0], d[1], top]], [0.0, 0.0, 1.0], edge.clone())
                    };
                    for i in 0..4 {
                        let j = (i + 1) % 4;
                        rim(shaft[i], shaft[j], inner[j], inner[i]);
                    }
                } else {
                    face(out, &shaft.map(|p| [p[0], p[1], roof_z]), [0.0, 0.0, 1.0], self.roof_paint(false));
                }
                if self.podium > 0.0 {
                    // Plant room on top: a small box set back from the edges.
                    let crown = Massing {
                        half: [self.half[0] * 0.35, self.half[1] * 0.4],
                        ..self.clone()
                    }
                    .corners(0.0);
                    self.walls(&crown, &|_| top, top + 3.0, out);
                    face(out, &crown.map(|p| [p[0], p[1], top + 3.0]), [0.0, 0.0, 1.0], self.roof_paint(true));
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
                face(out, &[e[0], e[1], ridge[1], ridge[0]], outward(&[e[0], e[1]], centre), self.roof_paint(false));
                face(out, &[e[2], e[3], ridge[0], ridge[1]], outward(&[e[2], e[3]], centre), self.roof_paint(false));
                if let Roof::Gable(_) = self.roof {
                    // Gable walls up to the ridge, and the roof's end edges.
                    let w = shaft.map(|p| [p[0], p[1], roof_z]);
                    let r = |s: f32| [self.centre[0] + self.axis[0] * s, self.centre[1] + self.axis[1] * s, roof_z + rise];
                    face(out, &[w[3], w[0], r(-self.half[0])], outward(&[w[3], w[0]], centre), self.wall_paint());
                    face(out, &[w[1], w[2], r(self.half[0])], outward(&[w[1], w[2]], centre), self.wall_paint());
                } else {
                    face(out, &[e[1], e[2], ridge[1]], outward(&[e[1], e[2]], centre), self.roof_paint(false));
                    face(out, &[e[3], e[0], ridge[0]], outward(&[e[3], e[0]], centre), self.roof_paint(false));
                }
            }
        }
    }

    /// Four walls from `bottom(corner)` up to `top`, with windows.
    fn walls(&self, ring: &[P; 4], bottom: &dyn Fn(P) -> f32, top: f32, out: &mut Builder) {
        let centre = [self.centre[0], self.centre[1], top];
        for i in 0..4 {
            let (a, b) = (ring[i], ring[(i + 1) % 4]);
            let quad = [[a[0], a[1], bottom(a)], [b[0], b[1], bottom(b)], [b[0], b[1], top], [a[0], a[1], top]];
            let normal = outward(&[quad[0], quad[1]], centre);
            face(out, &quad, normal, self.wall_paint());
            self.windows(a, b, bottom(a).max(bottom(b)), top, normal, i, out);
        }
    }

    /// The facade split: floors, then bays, each bay one window.
    #[allow(clippy::too_many_arguments)]
    fn windows(&self, a: P, b: P, bottom: f32, top: f32, normal: V, side: usize, out: &mut Builder) {
        if self.barn || self.windows.kind == WindowKind::None {
            return;
        }
        let length = (b[0] - a[0]).hypot(b[1] - a[1]);
        let along = [(b[0] - a[0]) / length, (b[1] - a[1]) / length];
        let floors = ((top - bottom - 0.6) / FLOOR).floor() as i32;
        let lift = 0.06;
        let at = |s: f32, z: f32| [a[0] + along[0] * s + normal[0] * lift, a[1] + along[1] * s + normal[1] * lift, z];
        let pane = |out: &mut Builder, s0: f32, s1: f32, z0: f32, z1: f32| {
            face(out, &[at(s0, z0), at(s1, z0), at(s1, z1), at(s0, z1)], normal, Paint::Window);
        };
        if self.windows.kind == WindowKind::Bands {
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
        let bay = self.windows.bay.max(1.0);
        let bays = ((length - 0.8) / bay).floor() as i32;
        if bays < 1 {
            return;
        }
        let margin = (length - bays as f32 * bay) * 0.5;
        let shops = self.windows.shops && floors >= 3;
        for f in 0..floors {
            let z = bottom + f as f32 * FLOOR;
            for k in 0..bays {
                // Some bays of small houses stay blank.
                if self.windows.blank > 0.0
                    && hash01(self.seed ^ 77, (side as i64) * 64 + i64::from(k), i64::from(f)) < self.windows.blank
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
    fn band(&self, ring: &[P; 4], z0: f32, z1: f32, palette: Paint, out: &mut Builder) {
        let centre = [self.centre[0], self.centre[1], z0];
        for i in 0..4 {
            let (a, b) = (ring[i], ring[(i + 1) % 4]);
            let quad = [[a[0], a[1], z0], [b[0], b[1], z0], [b[0], b[1], z1], [a[0], a[1], z1]];
            face(out, &quad, outward(&[quad[0], quad[1]], centre), palette.clone());
        }
    }

    /// The inner face of a parapet, facing the roof.
    fn band_inside(&self, ring: &[P; 4], z0: f32, z1: f32, out: &mut Builder) {
        let centre = [self.centre[0], self.centre[1], z0];
        for i in 0..4 {
            let (a, b) = (ring[i], ring[(i + 1) % 4]);
            let quad = [[a[0], a[1], z0], [b[0], b[1], z0], [b[0], b[1], z1], [a[0], a[1], z1]];
            let n = outward(&[quad[0], quad[1]], centre);
            face(out, &quad, [-n[0], -n[1], 0.0], self.roof_paint(true));
        }
    }
}

/// A convex planar polygon wound to face `hint`.
fn face(out: &mut Builder, points: &[V], hint: V, paint: Paint) {
    out.face_towards(points, hint, paint);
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
    use crate::theme::Theme;

    fn lot<'a>(theme: &'a Theme, id: &str, seed: u64) -> BuildingLot<'a> {
        let style = theme.style_named(id).unwrap();
        let texels: Vec<P> = (0..3).flat_map(|x| (0..4).map(move |y| [x as f32 * 3.0, y as f32 * 3.0])).collect();
        let (centre, axis, half) = rectangle_of(&texels, [1.0, 0.0], 3.0);
        BuildingLot { style, spec: theme.spec(style), centre, axis, half, base: 0.0, eave: 6.0, level: 7, tone: 1, seed, barn: None }
    }

    fn mesh(lot: &BuildingLot) -> Vec<(V, V, Paint)> {
        let mut out = Builder::new(lot);
        out.standard(lot);
        out.triangles
    }

    #[test]
    fn footprint_matches_the_texels_and_runs_along_the_long_side() {
        let theme = Theme::default();
        let lot = lot(&theme, "suburb", 1);
        // 3 x 4 texels of 3 units, less the setback.
        assert!((lot.half[0] - (6.0 - 0.35)).abs() < 1e-4, "{:?}", lot.half);
        assert!((lot.half[1] - (4.5 - 0.35)).abs() < 1e-4, "{:?}", lot.half);
        assert!(lot.axis[0].abs() < 1e-6 && (lot.axis[1].abs() - 1.0).abs() < 1e-6);
    }

    #[test]
    fn every_face_points_away_from_the_building() {
        let theme = Theme::default();
        for (id, seed) in [("suburb", 1), ("suburb", 9), ("old_town", 3), ("urban", 5), ("towers", 2)] {
            let mut lot = lot(&theme, id, seed);
            if id == "towers" {
                lot.half = [14.0, 9.0];
                lot.eave = 45.0;
            }
            let triangles = mesh(&lot);
            assert!(!triangles.is_empty());
            for tri in triangles.chunks_exact(3) {
                let [a, b, c] = [tri[0].0, tri[1].0, tri[2].0];
                let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
                let n = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
                let stored = tri[0].1;
                // Counterclockwise from outside: the winding agrees with the normal.
                assert!(n[0] * stored[0] + n[1] * stored[1] + n[2] * stored[2] > 0.0, "{id}");
            }
        }
    }

    #[test]
    fn roofs_cover_the_walls() {
        let theme = Theme::default();
        let lot = lot(&theme, "old_town", 3);
        let massing = Massing::design(&lot);
        let top = mesh(&lot).iter().map(|v| v.0[2]).fold(f32::MIN, f32::max);
        let (Roof::Gable(rise) | Roof::Hip(rise)) = massing.roof else { panic!("old town roofs are pitched") };
        assert!((top - massing.eave - rise).abs() < 1e-3, "top {top}");
    }

    #[test]
    fn styles_without_windows_have_none() {
        let mut theme = Theme::default();
        theme.styles[1].windows.kind = WindowKind::None;
        let lot = lot(&theme, "urban", 5);
        assert!(mesh(&lot).iter().all(|t| t.2 != Paint::Window));
    }
}
