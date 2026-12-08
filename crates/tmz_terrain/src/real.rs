//! Registered, offline elevation and OSM inputs prepared by tools/fetch_real_maps.py.
use crate::{BuildingFootprint, Cell, Terrain};
use serde::Deserialize;

#[derive(Deserialize)]
pub struct RealCity {
    pub version: u32,
    pub origin: [f32; 2],
    pub step: f32,
    pub width: usize,
    pub height: usize,
    pub heights_m: Vec<f32>,
    pub vertical_scale: f32,
    pub datum_m: f32,
    pub roads: Vec<RealRoad>,
    pub buildings: Vec<RealBuilding>,
    pub places: Vec<RealPlace>,
    pub land: Vec<RealLand>,
}
#[derive(Deserialize)]
pub struct RealRoad {
    pub a: [f32; 2],
    pub b: [f32; 2],
    pub width: f32,
    pub bridge: bool,
}
#[derive(Deserialize)]
pub struct RealBuilding {
    pub rings: Vec<Vec<[f32; 2]>>,
    pub height: f32,
    pub tone: u8,
}
#[derive(Deserialize)]
pub struct RealPlace {
    pub id: String,
    pub name: String,
    pub position: [f32; 2],
    pub kind: String,
}
#[derive(Deserialize)]
pub struct RealLand {
    pub kind: String,
    pub rings: Vec<Vec<[f32; 2]>>,
}

impl RealCity {
    pub fn load(path: &std::path::Path) -> Result<Self, String> {
        let city: Self = serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?;
        if city.version != 1
            || city.width < 2
            || city.height < 2
            || city.heights_m.len() != city.width * city.height
            || !city.step.is_finite()
            || city.step <= 0.
            || !city.vertical_scale.is_finite()
            || city.vertical_scale <= 0.
            || !city.datum_m.is_finite()
            || city.origin.iter().any(|x| !x.is_finite())
            || city.heights_m.iter().any(|h| !h.is_finite())
        {
            return Err("invalid real-city elevation grid".into());
        }
        Ok(city)
    }
    pub fn elevation(&self, p: [f32; 2]) -> f32 {
        let x = ((p[0] - self.origin[0]) / self.step).clamp(0., (self.width - 1) as f32);
        let y = ((p[1] - self.origin[1]) / self.step).clamp(0., (self.height - 1) as f32);
        let x0 = x.floor() as usize;
        let y0 = y.floor() as usize;
        let x1 = (x0 + 1).min(self.width - 1);
        let y1 = (y0 + 1).min(self.height - 1);
        let at = |x, y| self.heights_m[y * self.width + x];
        let top = at(x0, y0) * (1. - x.fract()) + at(x1, y0) * x.fract();
        let bottom = at(x0, y1) * (1. - x.fract()) + at(x1, y1) * x.fract();
        ((top * (1. - y.fract()) + bottom * y.fract()) - self.datum_m) * self.vertical_scale
    }
    pub fn terrain(&self) -> Terrain {
        let size = [
            (self.width - 1) as f32 * self.step,
            (self.height - 1) as f32 * self.step,
        ];
        let texel = 3.;
        let width = (size[0] / texel).round() as usize;
        let height = (size[1] / texel).round() as usize;
        let mut terrain = Terrain {
            origin: self.origin,
            texel,
            width,
            height,
            cells: vec![Cell::Grass(1); width * height],
            theme: crate::theme::builtin().clone(),
        };
        // Raster ground colors only: real buildings and roads remain vector meshes.
        for feature in &self.land {
            let cell = match feature.kind.as_str() {
                "water" | "sea" => Cell::Water(0),
                "forest" => Cell::Forest(1),
                _ => Cell::Park(9),
            };
            for triangle in crate::roof_triangles(&feature.rings) {
                let lo = [
                    triangle.iter().map(|p| p[0]).fold(f32::MAX, f32::min),
                    triangle.iter().map(|p| p[1]).fold(f32::MAX, f32::min),
                ];
                let hi = [
                    triangle.iter().map(|p| p[0]).fold(f32::MIN, f32::max),
                    triangle.iter().map(|p| p[1]).fold(f32::MIN, f32::max),
                ];
                let x0 = ((lo[0] - self.origin[0]) / texel).floor().max(0.) as usize;
                let x1 = ((hi[0] - self.origin[0]) / texel).ceil().max(0.) as usize;
                let y0 = ((lo[1] - self.origin[1]) / texel).floor().max(0.) as usize;
                let y1 = ((hi[1] - self.origin[1]) / texel).ceil().max(0.) as usize;
                for y in y0..y1.min(height) {
                    for x in x0..x1.min(width) {
                        let p = [
                            self.origin[0] + (x as f32 + 0.5) * texel,
                            self.origin[1] + (y as f32 + 0.5) * texel,
                        ];
                        let cross = |a: [f32; 2], b: [f32; 2]| {
                            (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
                        };
                        let c = [
                            cross(triangle[0], triangle[1]),
                            cross(triangle[1], triangle[2]),
                            cross(triangle[2], triangle[0]),
                        ];
                        if c.iter().all(|x| *x >= 0.) || c.iter().all(|x| *x <= 0.) {
                            terrain.cells[y * width + x] = cell;
                        }
                    }
                }
            }
        }
        terrain
    }
    pub fn footprints(&self) -> Vec<(BuildingFootprint, u8)> {
        self.buildings
            .iter()
            .map(|building| {
                let mut rings = building.rings.clone();
                for (i, ring) in rings.iter_mut().enumerate() {
                    let origin = ring[0];
                    let area = ring
                        .iter()
                        .enumerate()
                        .map(|(j, a)| {
                            let b = ring[(j + 1) % ring.len()];
                            (a[0] - origin[0]) as f64 * (b[1] - origin[1]) as f64
                                - (b[0] - origin[0]) as f64 * (a[1] - origin[1]) as f64
                        })
                        .sum::<f64>();
                    if (area > 0.) != (i == 0) {
                        ring.reverse();
                    }
                }
                (
                    BuildingFootprint {
                        rings,
                        height: building.height,
                        sample: 0,
                    },
                    building.tone % 4,
                )
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> RealCity {
        RealCity {
            version: 1,
            origin: [0., 0.],
            step: 12.,
            width: 3,
            height: 3,
            heights_m: vec![200., 212., 224., 212., 224., 236., 224., 236., 248.],
            vertical_scale: 0.5,
            datum_m: 200.,
            roads: vec![RealRoad {
                a: [1., 1.],
                b: [23., 23.],
                width: 2.,
                bridge: false,
            }],
            buildings: vec![RealBuilding {
                rings: vec![vec![[2., 2.], [8., 2.], [8., 8.], [2., 8.]]],
                height: 10.,
                tone: 1,
            }],
            places: vec![RealPlace {
                id: "node/1".into(),
                name: "A real place".into(),
                position: [6., 6.],
                kind: "school".into(),
            }],
            land: vec![],
        }
    }
    #[test]
    fn road_crossing_water_stays_above_it_on_flat_and_sloped_ground() {
        for sloped in [false, true] {
            let mut source = fixture();
            if !sloped { source.heights_m.fill(200.); }
            source.buildings.clear();
            source.land = vec![RealLand {
                kind: "water".into(),
                rings: vec![vec![[0., 0.], [24., 0.], [24., 24.], [0., 24.]]],
            }];
            for bridge in [false, true] {
                source.roads[0].bridge = bridge;
                let bytes = crate::baked::bake_city_with_sources(&tmz_map::Map::default(), Some(&source));
                let city = crate::baked::load_city(&bytes, crate::Season::Summer).unwrap();
                assert!(!city.water.positions.is_empty());
                let water_height = city.water.positions.iter().map(|p| {
                    p[2] - source.elevation([p[0], -p[1]])
                }).fold(f32::NEG_INFINITY, f32::max);
                let roads: Vec<_> = city.meshes.iter().flat_map(|mesh| &mesh.positions).collect();
                assert!(!roads.is_empty());
                for p in roads {
                    let deck_height = p[2] - source.elevation([p[0], -p[1]]);
                    assert!(deck_height > water_height + 0.1,
                        "road deck {deck_height} must clear water {water_height}");
                }
            }
        }
    }
    #[test]
    fn elevation_registration_and_interpolation() {
        let city = fixture();
        assert_eq!(city.elevation([0., 0.]), 0.);
        assert_eq!(city.elevation([6., 6.]), 6.);
        assert_eq!(city.elevation([24., 24.]), 24.);
        assert_eq!(city.elevation([-12., -12.]), 0.);
    }
    #[test]
    #[ignore = "requires OVERWORLD_CITY_FIXTURES"]
    fn bake_drapes_geometry_and_preserves_ground_uvs_and_pois() {
        let map = crate::fixtures::map();
        let source = fixture();
        let bytes = crate::baked::bake_city_with_sources(&map, Some(&source));
        let city = crate::baked::load_city(&bytes, crate::Season::Summer).unwrap();
        assert_eq!(city.ground_mesh.positions.len(), 9);
        assert_eq!(city.ground_mesh.positions[0], [0., 0., 0.]);
        assert_eq!(city.ground_mesh.positions[8], [24., -24., 24.]);
        assert_eq!(city.ground_mesh.uvs[0], [0., 0.]);
        assert_eq!(city.ground_mesh.uvs[8], [1., 1.]);
        assert_eq!(city.places.len(), 1);
        assert_eq!(city.places[0].name, "A real place");
        assert_eq!(city.places[0].position, [6., -6., 8.]);
        let roofs: Vec<_> = city
            .meshes
            .iter()
            .flat_map(|m| m.positions.iter().zip(&m.normals).zip(&m.palette))
            .filter_map(|((p, n), palette)| (*palette != crate::baked::palette::ROAD && n[2] > 0.9).then_some(p[2]))
            .collect();
        assert!(!roofs.is_empty());
        assert!(
            roofs.iter().all(|h| (*h - 18.).abs() < 0.001),
            "roof must stay level above the highest foundation"
        );
        let roads: Vec<_> = city
            .meshes
            .iter()
            .flat_map(|m| m.positions.iter().zip(&m.palette))
            .filter(|(_, palette)| **palette == crate::baked::palette::ROAD)
            .collect();
        assert!(!roads.is_empty());
        for (p, _) in roads {
            assert!((p[2] - (source.elevation([p[0], -p[1]]) + crate::roads::SURFACE_HEIGHT)).abs() < 0.001);
        }
        assert!(city.navigation_height > 24.);
    }
    #[test]
    #[ignore = "requires OVERWORLD_CITY_FIXTURES"]
    fn cached_luxembourg_sources_have_measured_relief_and_real_features() {
        let path = &crate::fixtures::root().join("real_maps/luxembourg.json");
        let city = RealCity::load(path).unwrap();
        let lo = city.heights_m.iter().copied().fold(f32::MAX, f32::min);
        let hi = city.heights_m.iter().copied().fold(f32::MIN, f32::max);
        assert!(hi - lo > 150.);
        assert!(
            city.buildings.len() > 20000 && city.roads.len() > 50000 && city.places.len() > 1000
        );
        for building in &city.buildings {
            assert!(building.height.is_finite() && building.height > 0.);
            assert!(
                building
                    .rings
                    .iter()
                    .all(|ring| ring.len() >= 3 && ring.iter().flatten().all(|v| v.is_finite()))
            );
        }
        for (building, _) in city.footprints() {
            let area = |ring: &[[f32; 2]]| {
                let origin = ring[0];
                ring.iter()
                    .enumerate()
                    .map(|(i, a)| {
                        let b = ring[(i + 1) % ring.len()];
                        (a[0] - origin[0]) as f64 * (b[1] - origin[1]) as f64
                            - (b[0] - origin[0]) as f64 * (a[1] - origin[1]) as f64
                    })
                    .sum::<f64>()
                    * 0.5
            };
            let expected = building.rings.iter().map(|ring| area(ring)).sum::<f64>();
            let actual = crate::roof_triangles(&building.rings)
                .iter()
                .map(|triangle| area(triangle).abs())
                .sum::<f64>();
            assert!(
                (expected - actual).abs() < expected.abs() * 0.01 + 0.05,
                "OSM roof tessellation must preserve holes and polygon area: {expected} vs {actual}"
            );
        }
    }
}
