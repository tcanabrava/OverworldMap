//! Vector outlines reconstructed from connected semantic building instances.
use crate::{Cell, Terrain};
use std::collections::{BTreeMap, BTreeSet};

type Point = [f32; 2];
type Corner = (i32, i32);

/// Rings are in map coordinates (y down). Outer rings wind clockwise and
/// courtyards counterclockwise. All rings belong to the same height instance.
#[derive(Debug)]
pub struct BuildingFootprint {
    pub rings: Vec<Vec<Point>>,
    pub height: f32,
    /// Representative semantic texel, for seasonal material selection.
    pub sample: usize,
}

impl Terrain {
    pub fn building_footprints(&self, seed: u64) -> Vec<BuildingFootprint> {
        let heights = self.heights(seed);
        let mut ids = vec![usize::MAX; self.cells.len()];
        let mut buildings = Vec::new();
        for start in 0..self.cells.len() {
            if ids[start] != usize::MAX {
                continue;
            }
            let Cell::Roof { style, tone, .. } = self.cells[start] else {
                continue;
            };
            let id = buildings.len();
            let mut cells = vec![start];
            ids[start] = id;
            let mut cursor = 0;
            while cursor < cells.len() {
                let i = cells[cursor];
                cursor += 1;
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
                    if ids[j] == usize::MAX
                        && matches!(self.cells[j], Cell::Roof { style:s, tone:t, .. } if s==style && t==tone)
                    {
                        ids[j] = id;
                        cells.push(j);
                    }
                }
            }
            let mut edges: BTreeMap<Corner, BTreeSet<Corner>> = BTreeMap::new();
            for i in cells {
                let (x, y) = ((i % self.width) as i32, (i / self.width) as i32);
                for (nx, ny, a, b) in [
                    (x, y - 1, (x, y), (x + 1, y)),
                    (x + 1, y, (x + 1, y), (x + 1, y + 1)),
                    (x, y + 1, (x + 1, y + 1), (x, y + 1)),
                    (x - 1, y, (x, y + 1), (x, y)),
                ] {
                    if nx < 0
                        || ny < 0
                        || nx as usize >= self.width
                        || ny as usize >= self.height
                        || ids[ny as usize * self.width + nx as usize] != id
                    {
                        edges.entry(a).or_default().insert(b);
                    }
                }
            }
            let mut rings = Vec::new();
            while let Some((&first, next)) = edges.first_key_value() {
                let mut previous = first;
                let mut current = *next.first().unwrap();
                let mut ring = vec![[first.0 as f32, first.1 as f32]];
                remove_edge(&mut edges, first, current);
                while current != first {
                    ring.push([current.0 as f32, current.1 as f32]);
                    let direction = (current.0 - previous.0, current.1 - previous.1);
                    let next = *edges[&current]
                        .iter()
                        .min_by_key(|next| {
                            let d = (next.0 - current.0, next.1 - current.1);
                            let cross = direction.0 * d.1 - direction.1 * d.0;
                            let dot = direction.0 * d.0 + direction.1 * d.1;
                            if cross > 0 {
                                0
                            } else if dot > 0 {
                                1
                            } else if cross < 0 {
                                2
                            } else {
                                3
                            }
                        })
                        .unwrap();
                    remove_edge(&mut edges, current, next);
                    previous = current;
                    current = next;
                }
                rings.push(ring);
            }
            let outer: Vec<_> = rings
                .iter()
                .filter(|ring| area(ring) > 0.0)
                .flatten()
                .copied()
                .collect();
            let hull = simplify(&convex_hull(&outer), 0.35);
            let holes: Vec<_> = rings.into_iter().filter(|ring| area(ring) < 0.0).collect();
            let mut original = vec![hull];
            original.extend(holes);
            let mut refined = vec![original[0].clone()];
            refined.extend(original[1..].iter().map(|ring| simplify(ring, 0.7)));
            rings = if valid_rings(&refined, &original) {
                refined
            } else {
                original
            };
            for ring in &mut rings {
                for p in ring {
                    p[0] = self.origin[0] + p[0] * self.texel;
                    p[1] = self.origin[1] + p[1] * self.texel;
                }
            }
            buildings.push(BuildingFootprint {
                rings,
                height: heights[start],
                sample: start,
            });
        }
        buildings
    }
}

/// Andrew's monotone chain: discard inward steps and collinear raster corners.
pub(crate) fn convex_hull(points: &[Point]) -> Vec<Point> {
    let mut points = points.to_vec();
    points.sort_by(|a, b| a[0].total_cmp(&b[0]).then(a[1].total_cmp(&b[1])));
    points.dedup();
    let mut lower = Vec::new();
    let mut upper = Vec::new();
    for point in &points {
        while lower.len() >= 2
            && cross(lower[lower.len() - 2], lower[lower.len() - 1], *point) <= 0.0
        {
            lower.pop();
        }
        lower.push(*point);
    }
    for point in points.iter().rev() {
        while upper.len() >= 2
            && cross(upper[upper.len() - 2], upper[upper.len() - 1], *point) <= 0.0
        {
            upper.pop();
        }
        upper.push(*point);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

fn remove_edge(edges: &mut BTreeMap<Corner, BTreeSet<Corner>>, a: Corner, b: Corner) {
    let next = edges.get_mut(&a).unwrap();
    next.remove(&b);
    if next.is_empty() {
        edges.remove(&a);
    }
}
fn cross(a: Point, b: Point, c: Point) -> f32 {
    (b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])
}
fn area(ring: &[Point]) -> f32 {
    (0..ring.len())
        .map(|i| {
            let a = ring[i];
            let b = ring[(i + 1) % ring.len()];
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f32>()
        * 0.5
}
fn simplify(ring: &[Point], tolerance: f32) -> Vec<Point> {
    fn chain(points: &[Point], tolerance: f32, out: &mut Vec<Point>) {
        let a = points[0];
        let b = points[points.len() - 1];
        let mut farthest = 0;
        let mut distance = 0.0;
        for (i, p) in points.iter().enumerate().skip(1).take(points.len() - 2) {
            let d = crate::geom::seg_dist(*p, a, b);
            if d > distance {
                distance = d;
                farthest = i;
            }
        }
        if distance > tolerance {
            chain(&points[..=farthest], tolerance, out);
            chain(&points[farthest..], tolerance, out);
        } else {
            out.push(a);
        }
    }
    if ring.len() < 4 {
        return ring.to_vec();
    }
    let split = (1..ring.len())
        .max_by(|&a, &b| {
            crate::geom::dist2(ring[0], ring[a]).total_cmp(&crate::geom::dist2(ring[0], ring[b]))
        })
        .unwrap();
    let mut result = Vec::new();
    chain(&ring[..=split], tolerance, &mut result);
    let mut rest = ring[split..].to_vec();
    rest.push(ring[0]);
    chain(&rest, tolerance, &mut result);
    result
}
fn valid_rings(rings: &[Vec<Point>], original: &[Vec<Point>]) -> bool {
    for (i, ring) in rings.iter().enumerate() {
        if ring.len() < 3 || area(ring) * area(&original[i]) <= 0.0 {
            return false;
        }
        for a in 0..ring.len() {
            for (j, other) in rings.iter().enumerate().skip(i) {
                for b in 0..other.len() {
                    if i == j && (a == b || (a + 1) % ring.len() == b || (b + 1) % ring.len() == a)
                    {
                        continue;
                    }
                    let (p, q, r, s) = (
                        ring[a],
                        ring[(a + 1) % ring.len()],
                        other[b],
                        other[(b + 1) % other.len()],
                    );
                    if cross(p, q, r) * cross(p, q, s) < 0.0
                        && cross(r, s, p) * cross(r, s, q) < 0.0
                    {
                        return false;
                    }
                }
            }
        }
    }
    true
}

/// Collapse straight wall runs only where their feet follow the same grade.
pub(crate) fn wall_outline(ring: &[Point], elevation: &impl Fn(Point) -> f32) -> Vec<(Point, f32)> {
    const PLAN_TOLERANCE: f32 = 0.002;
    const GRADE_TOLERANCE: f32 = 0.025;
    let samples: Vec<_> = ring.iter().map(|&p| (p, elevation(p))).collect();
    if samples.len() <= 3 {
        return samples;
    }
    let mut result = Vec::with_capacity(samples.len());
    let mut anchor = 0;
    result.push(samples[anchor]);
    for end in 2..samples.len() {
        let (a, za) = samples[anchor];
        let (b, zb) = samples[end];
        let d = [b[0] - a[0], b[1] - a[1]];
        let length_sq = d[0] * d[0] + d[1] * d[1];
        let straight_on_grade = length_sq > f32::EPSILON
            && samples[anchor + 1..end].iter().all(|&(p, z)| {
                let v = [p[0] - a[0], p[1] - a[1]];
                let t = (v[0] * d[0] + v[1] * d[1]) / length_sq;
                let offset = v[0] * d[1] - v[1] * d[0];
                t > 0.
                    && t < 1.
                    && offset * offset <= PLAN_TOLERANCE.powi(2) * length_sq
                    && (z - (za + (zb - za) * t)).abs() <= GRADE_TOLERANCE
            });
        if !straight_on_grade {
            anchor = end - 1;
            result.push(samples[anchor]);
        }
    }
    result.push(samples[samples.len() - 1]);
    if result.len() >= 3 { result } else { samples }
}

/// Building roofs use the original polygon vertices, including courtyard rings.
/// The scan tessellator remains a fallback for malformed source footprints.
pub(crate) fn building_roof_triangles(
    rings: &[Vec<Point>],
    triangulator: &mut earcut::Earcut<f64>,
    indices: &mut Vec<usize>,
) -> Vec<[Point; 3]> {
    if rings.is_empty() || rings.iter().any(|ring| ring.len() < 3) {
        return roof_triangles(rings);
    }
    let mut points = Vec::new();
    let mut holes = Vec::new();
    let mut expected_area = 0.;
    let cross64 = |a: Point, b: Point, c: Point| {
        let dx = |p: Point| f64::from(p[0]) - f64::from(a[0]);
        let dy = |p: Point| f64::from(p[1]) - f64::from(a[1]);
        dx(b) * dy(c) - dy(b) * dx(c)
    };
    for (i, ring) in rings.iter().enumerate() {
        if i != 0 {
            holes.push(points.len());
        }
        points.extend_from_slice(ring);
        let signed_area = ring[1..]
            .windows(2)
            .map(|pair| cross64(ring[0], pair[0], pair[1]))
            .sum::<f64>();
        expected_area += if i == 0 {
            signed_area.abs()
        } else {
            -signed_area.abs()
        };
    }
    indices.clear();
    triangulator.earcut(points.iter().map(|p| p.map(f64::from)), &holes, indices);
    let mut actual_area = 0.;
    let triangles: Vec<_> = indices
        .chunks_exact(3)
        .filter_map(|t| {
            let mut triangle = [points[t[0]], points[t[1]], points[t[2]]];
            let area = cross64(triangle[0], triangle[1], triangle[2]);
            if area.abs() <= 1e-5 {
                return None;
            }
            if area < 0. {
                triangle.swap(1, 2);
            }
            actual_area += area.abs();
            Some(triangle)
        })
        .collect();
    if expected_area > 0. && (actual_area - expected_area).abs() <= expected_area * 1e-5 + 1e-4 {
        triangles
    } else {
        roof_triangles(rings)
    }
}

/// Roof triangles from an even/odd scan conversion, preserving courtyards and
/// concave outlines without a fan that would fill holes or bridge concavities.
pub fn roof_triangles(rings: &[Vec<Point>]) -> Vec<[Point; 3]> {
    let mut levels: Vec<f32> = rings.iter().flatten().map(|p| p[1]).collect();
    levels.sort_by(f32::total_cmp);
    levels.dedup();
    let mut triangles = Vec::new();
    for band in levels.windows(2) {
        let middle = (band[0] + band[1]) * 0.5;
        let mut crossings = Vec::new();
        for ring in rings {
            for i in 0..ring.len() {
                let (a, b) = (ring[i], ring[(i + 1) % ring.len()]);
                if middle > a[1].min(b[1]) && middle < a[1].max(b[1]) {
                    let at = |y: f32| a[0] + (y - a[1]) / (b[1] - a[1]) * (b[0] - a[0]);
                    crossings.push((at(middle), at(band[0]), at(band[1])));
                }
            }
        }
        crossings.sort_by(|a, b| a.0.total_cmp(&b.0));
        for pair in crossings.chunks_exact(2) {
            let (l, r) = (pair[0], pair[1]);
            let (a, b, c, d) = (
                [l.1, band[0]],
                [r.1, band[0]],
                [r.2, band[1]],
                [l.2, band[1]],
            );
            for tri in [[a, b, c], [a, c, d]] {
                if cross(tri[0], tri[1], tri[2]).abs() > 1e-5 {
                    triangles.push(tri);
                }
            }
        }
    }
    triangles
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Shade, Style};

    fn terrain(width: usize, height: usize, filled: impl Fn(usize, usize) -> bool) -> Terrain {
        Terrain {
            width,
            height,
            origin: [0.0; 2],
            texel: 1.0,
            theme: crate::theme::builtin().clone(),
            cells: (0..height)
                .flat_map(|y| (0..width).map(move |x| (x, y)))
                .map(|(x, y)| {
                    if filled(x, y) {
                        Cell::Roof {
                            style: Style::URBAN,
                            tone: 0,
                            shade: Shade::Flat,
                            level: Cell::MAX_LEVEL,
                        }
                    } else {
                        Cell::Yard
                    }
                })
                .collect(),
        }
    }
    fn triangle_area(triangles: &[[Point; 3]]) -> f32 {
        triangles
            .iter()
            .map(|t| cross(t[0], t[1], t[2]).abs() * 0.5)
            .sum()
    }
    fn contains(p: Point, triangle: [Point; 3]) -> bool {
        let a = cross(triangle[0], triangle[1], p);
        let b = cross(triangle[1], triangle[2], p);
        let c = cross(triangle[2], triangle[0], p);
        (a >= 0.0 && b >= 0.0 && c >= 0.0) || (a <= 0.0 && b <= 0.0 && c <= 0.0)
    }

    #[test]
    fn rotated_building_has_straight_diagonal_walls() {
        let map = terrain(24, 24, |x, y| {
            (10..=20).contains(&(x + y)) && (x as i32 - y as i32).abs() <= 4
        });
        let buildings = map.building_footprints(7);
        assert_eq!(buildings.len(), 1);
        let ring = &buildings[0].rings[0];
        assert!(
            ring.len() <= 8,
            "outline should lose the raster staircase: {ring:?}"
        );
        assert!((0..ring.len()).any(|i| {
            let a = ring[i];
            let b = ring[(i + 1) % ring.len()];
            (a[0] - b[0]).abs() > 2.0 && (a[1] - b[1]).abs() > 2.0
        }));
    }

    #[test]
    fn concave_pixel_instance_becomes_convex_but_keeps_its_orientation() {
        let map = terrain(10, 10, |x, y| x < 3 || y < 3);
        let buildings = map.building_footprints(7);
        let ring = &buildings[0].rings[0];
        assert!(area(ring) > 51.0, "convex hull fills the L-shaped recess");
        for i in 0..ring.len() {
            assert!(
                cross(
                    ring[i],
                    ring[(i + 1) % ring.len()],
                    ring[(i + 2) % ring.len()]
                ) > 0.0,
                "no inward zigzags remain"
            );
        }
    }

    #[test]
    fn courtyard_is_open_and_roof_matches_outline_area() {
        let map = terrain(12, 12, |x, y| {
            (1..11).contains(&x)
                && (1..11).contains(&y)
                && !((4..8).contains(&x) && (4..8).contains(&y))
        });
        let buildings = map.building_footprints(7);
        assert_eq!(buildings.len(), 1);
        let rings = &buildings[0].rings;
        assert_eq!(rings.len(), 2);
        let triangles = building_roof_triangles(rings, &mut Default::default(), &mut Vec::new());
        assert!((triangle_area(&triangles) - 84.0).abs() < 0.001);
        assert!(!triangles.iter().any(|t| contains([6., 6.], *t)));
    }

    #[test]
    fn concave_roof_does_not_fill_the_missing_corner() {
        let rings = vec![vec![
            [0., 0.],
            [8., 0.],
            [8., 3.],
            [3., 3.],
            [3., 8.],
            [0., 8.],
        ]];
        let triangles = building_roof_triangles(&rings, &mut Default::default(), &mut Vec::new());
        assert!((triangle_area(&triangles) - 39.0).abs() < 0.001);
        assert!(!triangles.iter().any(|t| contains([6., 6.], *t)));
    }

    #[test]
    fn rotated_rectangle_roof_has_two_upward_triangles() {
        let rings = vec![vec![[3., 0.], [8., 5.], [5., 8.], [0., 3.]]];
        let triangles = building_roof_triangles(&rings, &mut Default::default(), &mut Vec::new());
        assert_eq!(triangles.len(), 2);
        assert!((triangle_area(&triangles) - 30.).abs() < 0.001);
        assert!(triangles.iter().all(|t| cross(t[0], t[1], t[2]) > 0.));
    }

    #[test]
    fn straight_wall_merges_on_constant_grade_and_preserves_terrain_breaks() {
        let ring = [[0., 0.], [3., 0.], [6., 0.], [9., 0.], [9., 3.], [0., 3.]];
        let straight = wall_outline(&ring, &|p| 0.5 * p[0]);
        assert_eq!(straight.len(), 4);
        assert_eq!(straight[1], ([9., 0.], 4.5));
        let broken = wall_outline(&ring, &|p| if p[0] == 3. { 2. } else { 0. });
        assert!(broken.contains(&([3., 0.], 2.)));
    }

    #[test]
    fn diagonal_contacts_do_not_merge_buildings() {
        let buildings = terrain(2, 2, |x, y| x == y).building_footprints(7);
        assert_eq!(buildings.len(), 2);
        assert!(buildings.iter().all(|b| b.rings.len() == 1));
    }

    #[test]
    #[ignore = "requires OVERWORLD_CITY_FIXTURES"]
    fn generated_city_outlines_are_finite_and_tessellate() {
        let map = crate::fixtures::map();
        let terrain = crate::generate(&map, 1867);
        let buildings = terrain.building_footprints(1867);
        assert!(!buildings.is_empty());
        for building in buildings {
            let triangles = roof_triangles(&building.rings);
            let expected = building.rings.iter().map(|ring| area(ring)).sum::<f32>();
            // Coordinates in the real map can be large; allow floating point
            // cancellation proportional to the total polygon area.
            let actual = triangle_area(&triangles);
            assert!(
                (actual - expected).abs() < expected.abs() * 0.02 + 2.0,
                "roof area {actual} != {expected}"
            );
            assert!(triangles.iter().flatten().flatten().all(|v| v.is_finite()));
        }
    }
}
