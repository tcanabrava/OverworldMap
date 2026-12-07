//! Vector coastlines triangulated and fitted to terrain at build time.
use crate::{real::RealCity, roof_triangles};
use tmz_map::Map;
#[derive(Default)]
pub struct WaterMesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
}
pub fn bake(map: &Map, real: Option<&RealCity>) -> WaterMesh {
    let mut triangles = Vec::new();
    let mut mesh = WaterMesh::default();
    if let Some(real) = real {
        for land in &real.land {
            match land.kind.as_str() {
                "water" => triangles.extend(roof_triangles(&land.rings)),
                "sea" => {
                    let sea_level = -real.datum_m * real.vertical_scale;
                    for triangle in roof_triangles(&land.rings) {
                        emit_triangle(triangle, &|_| sea_level, &mut mesh);
                    }
                }
                _ => {}
            }
        }
    } else {
        for river in &map.rivers {
            for pair in river.points.windows(2) {
                let road = crate::roads::RoadSegment {
                    a: pair[0],
                    b: pair[1],
                    width: 14.,
                };
                for triangle in crate::roads::road_triangles_with_caps(&road, 8) {
                    triangles.push(triangle.map(|p| [p[0], -p[1]]));
                }
            }
        }
    }
    for triangle in triangles {
        tessellate(
            triangle,
            &|p| real.map_or(0., |r| r.elevation(p)),
            &mut mesh,
        );
    }
    mesh
}
fn tessellate(mut t: [[f32; 2]; 3], elevation: &impl Fn([f32; 2]) -> f32, mesh: &mut WaterMesh) {
    let length = |a: [f32; 2], b: [f32; 2]| (a[0] - b[0]).hypot(a[1] - b[1]);
    let edge = (0..3)
        .max_by(|&i, &j| length(t[i], t[(i + 1) % 3]).total_cmp(&length(t[j], t[(j + 1) % 3])))
        .unwrap();
    if length(t[edge], t[(edge + 1) % 3]) > 24. {
        t.rotate_left(edge);
        let mid = [(t[0][0] + t[1][0]) * 0.5, (t[0][1] + t[1][1]) * 0.5];
        tessellate([t[0], mid, t[2]], elevation, mesh);
        tessellate([mid, t[1], t[2]], elevation, mesh);
        return;
    }
    emit_triangle(t, elevation, mesh);
}

fn emit_triangle(t: [[f32; 2]; 3], elevation: &impl Fn([f32; 2]) -> f32, mesh: &mut WaterMesh) {
    let mut p = t.map(|p| [p[0], -p[1], elevation(p) + 0.8]);
    let mut u = [0.; 3];
    let mut v = [0.; 3];
    for i in 0..3 {
        u[i] = p[1][i] - p[0][i];
        v[i] = p[2][i] - p[0][i];
    }
    let mut n = [
        u[1] * v[2] - u[2] * v[1],
        u[2] * v[0] - u[0] * v[2],
        u[0] * v[1] - u[1] * v[0],
    ];
    let len = n.iter().map(|v| v * v).sum::<f32>().sqrt();
    if len < 0.00001 {
        return;
    }
    if n[2] < 0. {
        p.swap(1, 2);
        n = n.map(|v| -v);
    }
    n = n.map(|v| v / len);
    mesh.positions.extend(p);
    mesh.normals.extend([n; 3]);
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn preserves_islands_and_upward_normals_on_slopes() {
        let rings = vec![
            vec![[0., 0.], [100., 0.], [100., 100.], [0., 100.]],
            vec![[40., 40.], [40., 60.], [60., 60.], [60., 40.]],
        ];
        let mut mesh = WaterMesh::default();
        for t in roof_triangles(&rings) {
            tessellate(t, &|p| p[0] * 0.1, &mut mesh);
        }
        let mut area = 0.;
        for t in mesh.positions.chunks_exact(3) {
            let center = [
                (t[0][0] + t[1][0] + t[2][0]) / 3.,
                -(t[0][1] + t[1][1] + t[2][1]) / 3.,
            ];
            assert!(!(center[0] > 40. && center[0] < 60. && center[1] > 40. && center[1] < 60.));
            area += ((t[1][0] - t[0][0]) * (t[2][1] - t[0][1])
                - (t[1][1] - t[0][1]) * (t[2][0] - t[0][0]))
                .abs()
                * 0.5;
        }
        assert!((area - 9600.).abs() < 0.1);
        for n in mesh.normals {
            assert!(n[2] > 0.);
            assert!((n.iter().map(|v| v * v).sum::<f32>() - 1.).abs() < 0.0001);
        }
    }
}
