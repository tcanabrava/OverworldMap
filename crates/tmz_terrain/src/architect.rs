//! Custom building geometry.
//!
//! The generator decides where buildings stand: which blocks are built,
//! each building's rectangle, lined up with its street, and its height. An
//! [`Architect`] decides what stands there. Implement one in your game,
//! register it on the [`Theme`](crate::theme::Theme) with
//! [`with_architect`](crate::theme::Theme::with_architect), and name it in
//! a style's `architect` field:
//!
//! ```
//! use tmz_terrain::architect::{Architect, Builder, BuildingLot, Paint};
//! use tmz_terrain::theme::{Rgb, Theme};
//!
//! /// A crystal spire on every lot.
//! struct Crystals;
//!
//! impl Architect for Crystals {
//!     fn build(&self, lot: &BuildingLot, out: &mut Builder) {
//!         let [x, y] = lot.centre;
//!         let base = lot.corners(lot.half[1] * 0.3).map(|[x, y]| [x, y, lot.base]);
//!         let tip = [x, y, lot.base + lot.eave * 2.0];
//!         let glow = Paint::Color(Rgb::new(150, 220, 255));
//!         for i in 0..4 {
//!             out.face(&[base[i], base[(i + 1) % 4], tip], glow.clone());
//!         }
//!     }
//! }
//!
//! let mut theme = Theme::default().with_architect("crystal", Crystals);
//! theme.styles[0].architect = Some("crystal".into());
//! theme.validate().unwrap();
//! ```
//!
//! Coordinates are world units: x east, y north, z up. Faces must be
//! convex and planar; [`Builder::face`] winds them to face away from the
//! building's centre (or up), so either vertex order works.
//! [`Builder::standard`] builds the built-in building, to start from it.

use crate::cell::Style;
use crate::noise::hash01;
use crate::theme::{Rgb, Seasonal, StyleSpec};

/// Where a building goes and how big the generator wants it.
#[derive(Clone, Debug)]
pub struct BuildingLot<'a> {
    pub style: Style,
    pub spec: &'a StyleSpec,
    /// Centre of the rectangle, world units.
    pub centre: [f32; 2],
    /// Unit vector along the long side.
    pub axis: [f32; 2],
    /// Half the length (along `axis`) and half the width.
    pub half: [f32; 2],
    /// Ground height under the building.
    pub base: f32,
    /// Wall height the style asks for here, above `base`.
    pub eave: f32,
    /// How built-up the block is: 0 at the edge of town to
    /// [`Cell::MAX_LEVEL`](crate::Cell::MAX_LEVEL) at a district core.
    pub level: u8,
    /// Which of the style's roof colours.
    pub tone: u8,
    pub seed: u64,
    /// A farmstead barn, with its wall colour.
    pub barn: Option<Rgb>,
}

impl BuildingLot<'_> {
    /// The rectangle's corners, counterclockwise, shrunk by `inset`.
    pub fn corners(&self, inset: f32) -> [[f32; 2]; 4] {
        rectangle(self.centre, self.axis, [self.half[0] - inset, self.half[1] - inset])
    }

    /// A random number in 0..1, the same for this building in every bake.
    pub fn roll(&self, salt: u64) -> f32 {
        hash01(self.seed ^ salt, 0, 0)
    }
}

/// What a face is painted with.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum Paint {
    /// The style's roof colour for this tone, snowy in winter if the style
    /// has snow; `dark` for edges and undersides.
    Roof { style: Style, tone: u8, dark: bool },
    /// The same colour all year.
    Color(Rgb),
    /// A colour per season.
    Seasonal(Seasonal<Rgb>),
    /// Window glass: dark by day, some panes lit at night.
    Window,
}

/// Triangles for one building.
#[derive(Default)]
pub struct Builder {
    pub(crate) triangles: Vec<([f32; 3], [f32; 3], Paint)>,
    /// Centre faces turn away from.
    pub(crate) centre: [f32; 3],
}

impl Builder {
    pub(crate) fn new(lot: &BuildingLot) -> Self {
        Builder { triangles: Vec::new(), centre: [lot.centre[0], lot.centre[1], lot.base] }
    }

    /// A convex planar polygon, turned to face away from the building's
    /// centre axis (horizontal faces face up).
    pub fn face(&mut self, points: &[[f32; 3]], paint: Paint) {
        let n = newell(points);
        let mid = points.iter().fold([0.0; 3], |s, p| [s[0] + p[0], s[1] + p[1], s[2] + p[2]]);
        let k = points.len().max(1) as f32;
        let hint = if n[2].abs() > 0.99 {
            [0.0, 0.0, 1.0]
        } else {
            [mid[0] / k - self.centre[0], mid[1] / k - self.centre[1], 0.01]
        };
        self.face_towards(points, hint, paint);
    }

    /// A convex planar polygon facing `towards`.
    pub fn face_towards(&mut self, points: &[[f32; 3]], towards: [f32; 3], paint: Paint) {
        let n = newell(points);
        let length = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
        if points.len() < 3 || length <= f32::EPSILON {
            return;
        }
        let mut n = n.map(|c| c / length);
        let flip = n[0] * towards[0] + n[1] * towards[1] + n[2] * towards[2] < 0.0;
        if flip {
            n = n.map(|c| -c);
        }
        for i in 1..points.len() - 1 {
            let tri = [points[0], points[i], points[i + 1]];
            let (u, v) = (sub(tri[1], tri[0]), sub(tri[2], tri[0]));
            let cross = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]];
            if cross.iter().map(|c| c * c).sum::<f32>() < 1e-8 {
                continue;
            }
            let order = if flip { [0, 2, 1] } else { [0, 1, 2] };
            for k in order {
                self.triangles.push((tri[k], n, paint.clone()));
            }
        }
    }

    /// Walls around `ring` (counterclockwise or not) from `z0` to `z1`,
    /// facing out, and a lid on top.
    pub fn prism(&mut self, ring: &[[f32; 2]], z0: f32, z1: f32, walls: Paint, top: Paint) {
        for i in 0..ring.len() {
            let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
            self.face(&[[a[0], a[1], z0], [b[0], b[1], z0], [b[0], b[1], z1], [a[0], a[1], z1]], walls.clone());
        }
        let lid: Vec<_> = ring.iter().map(|p| [p[0], p[1], z1]).collect();
        self.face_towards(&lid, [0.0, 0.0, 1.0], top);
    }

    /// The built-in building for this lot: the style's mass, roof and
    /// facade.
    pub fn standard(&mut self, lot: &BuildingLot) {
        crate::massing::Massing::design(lot).mesh(self);
    }
}

/// Code that builds a style's buildings. See the [module docs](self).
pub trait Architect: Send + Sync {
    fn build(&self, lot: &BuildingLot, out: &mut Builder);
}

pub(crate) fn rectangle(centre: [f32; 2], axis: [f32; 2], half: [f32; 2]) -> [[f32; 2]; 4] {
    let across = [-axis[1], axis[0]];
    let at = |s: f32, t: f32| [centre[0] + axis[0] * s + across[0] * t, centre[1] + axis[1] * s + across[1] * t];
    let (a, b) = (half[0], half[1]);
    [at(-a, -b), at(a, -b), at(a, b), at(-a, b)]
}

/// Newell's normal: robust for any planar polygon.
fn newell(points: &[[f32; 3]]) -> [f32; 3] {
    let mut n = [0.0f32; 3];
    for i in 0..points.len() {
        let (a, b) = (points[i], points[(i + 1) % points.len()]);
        n[0] += (a[1] - b[1]) * (a[2] + b[2]);
        n[1] += (a[2] - b[2]) * (a[0] + b[0]);
        n[2] += (a[0] - b[0]) * (a[1] + b[1]);
    }
    n
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
