//! Low-poly tree stands. One opaque mesh per tile keeps culling inexpensive.
use bevy::prelude::*;
use tmz_terrain::{Season, baked::TreePaint, forest::Tree};
use std::collections::BTreeMap;

const TILE: f32 = 256.;

pub(crate) fn meshes(trees: &[Tree], season: Season, paint: &TreePaint) -> impl Iterator<Item = Mesh> {
    let mut stands = BTreeMap::<_, Stand>::new();
    for &tree in trees {
        let tile = (Vec3::from(tree.position).truncate() / TILE)
            .floor()
            .as_ivec2();
        stands
            .entry((tile.x, tile.y))
            .or_default()
            .tree(tree, season, paint);
    }
    stands.into_values().map(|stand| {
        super::building_fade::city_mesh(&stand.positions, &stand.normals, &stand.colors)
    })
}

#[derive(Default)]
struct Stand {
    positions: Vec<[f32; 3]>,
    normals: Vec<[f32; 3]>,
    colors: Vec<[f32; 4]>,
}

impl Stand {
    fn face(&mut self, a: Vec3, b: Vec3, c: Vec3, color: [f32; 4]) {
        let normal = (b - a).cross(c - a).normalize_or_zero().to_array();
        self.positions
            .extend([a.to_array(), b.to_array(), c.to_array()]);
        self.normals.extend([normal; 3]);
        self.colors.extend([color; 3]);
    }

    fn branch(&mut self, from: Vec3, to: Vec3, radius: f32, color: [f32; 4]) {
        let axis = (to - from).normalize_or_zero();
        let u = axis.cross(Vec3::Y).normalize_or_zero();
        let v = axis.cross(u);
        let ring: [_; 3] = std::array::from_fn(|i| {
            let (sin, cos) = (i as f32 * std::f32::consts::TAU / 3.).sin_cos();
            radius * (u * cos + v * sin)
        });
        for i in 0..ring.len() {
            let j = (i + 1) % ring.len();
            self.face(from + ring[i], from + ring[j], to, color);
        }
    }

    fn tree(&mut self, tree: Tree, season: Season, paint: &TreePaint) {
        let base = Vec3::from(tree.position);
        let height = tree.height();
        let top = base + Vec3::Z * height;
        let bark = paint.bark;
        self.branch(base - Vec3::Z * 1.2, top, height * 0.053, bark);

        let turn = ((tree.variation >> 24) as f32 / 255.) * std::f32::consts::TAU;
        let ring: [_; 6] = std::array::from_fn(|i| {
            let (sin, cos) = (turn + i as f32 * std::f32::consts::TAU / 6.).sin_cos();
            Vec3::new(cos, sin, 0.)
        });
        if paint.bare && !tree.evergreen() {
            for (i, direction) in ring.into_iter().enumerate() {
                let root = base + Vec3::Z * height * (0.45 + (i % 3) as f32 * 0.09);
                let tip = root + (direction * 0.24 + Vec3::Z * 0.22) * height;
                self.branch(root, tip, height * 0.022, bark);
            }
            return;
        }

        if tree.evergreen() {
            for (tier, (low, high, radius)) in [(0.28, 0.76, 0.32), (0.53, 1., 0.25)]
                .into_iter()
                .enumerate()
            {
                let centre = base + Vec3::Z * height * low;
                let tip = base + Vec3::Z * height * high;
                let snow = paint.snow;
                for i in 0..ring.len() {
                    let a = centre + ring[i] * height * radius;
                    let b = centre + ring[(i + 1) % ring.len()] * height * radius;
                    let green = shade(paint.needles, 0.84 + tier as f32 * 0.12 + (i % 3) as f32 * 0.07);
                    if season == Season::Winter {
                        let sa = a.lerp(tip, 0.42);
                        let sb = b.lerp(tip, 0.42);
                        self.face(a, b, sb, green);
                        self.face(a, sb, sa, green);
                        self.face(sa, sb, tip, snow);
                    } else {
                        self.face(a, b, tip, green);
                    }
                }
            }
            return;
        }

        let hue = paint.foliage[((tree.variation >> 12) & 3) as usize];
        let centre = base + Vec3::Z * height * 0.72;
        let lower = base + Vec3::Z * height * 0.42;
        let edge = |i: usize| centre + ring[i] * height * (0.29 + (i % 3) as f32 * 0.025);
        for i in 0..ring.len() {
            let a = edge(i);
            let b = edge((i + 1) % ring.len());
            self.face(a, b, top, shade(hue, 0.88 + (i % 3) as f32 * 0.11));
            self.face(b, a, lower, shade(hue, 0.73));
        }
    }
}

fn shade([r, g, b, _]: [f32; 4], k: f32) -> [f32; 4] {
    [r * k, g * k, b * k, 1.]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn deciduous_trees_change_palette_then_lose_their_canopy() {
        let tree = Tree {
            position: [0.; 3],
            variation: 256,
        };
        let theme = tmz_terrain::theme::Theme::default();
        let grow = |season| {
            let mut stand = Stand::default();
            stand.tree(tree, season, &tmz_terrain::baked::SceneColors::of(&theme, season).trees);
            stand
        };
        let (summer, autumn, winter) = (grow(Season::Summer), grow(Season::Autumn), grow(Season::Winter));
        assert_eq!(summer.positions, autumn.positions);
        assert_ne!(summer.colors, autumn.colors);
        assert!(!winter.colors.is_empty());
        assert!(
            winter
                .colors
                .iter()
                .all(|color| *color == tmz_terrain::theme::Rgb::new(0x73, 0x51, 0x3b).linear())
        );
    }
}
