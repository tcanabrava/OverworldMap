//! Build-time geometric street previews. These do not assert pedestrian access or transit service.
use crate::{real::RealCity, roads::RoadSegment};
use tmz_map::Map;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BinaryHeap};

#[derive(Default, Serialize, Deserialize)]
pub struct StreetRoutes {
    #[serde(default)]
    pub shared: Vec<StreetGeometry>,
    pub links: Vec<StreetLink>,
    #[serde(default)]
    pub transit_rides: Vec<StreetGeometry>,
    #[serde(default)]
    pub transit_journeys: Vec<tmz_map::TransitJourney>,
}
#[derive(Serialize, Deserialize)]
pub struct StreetGeometry {
    #[serde(default)]
    pub stops: Vec<[f32; 3]>,
    pub segments: Vec<[[f32; 3]; 2]>,
    pub triangles: Vec<[[f32; 3]; 3]>,
}
#[derive(Serialize, Deserialize)]
pub struct StreetLink {
    #[serde(default)]
    pub indices: Vec<usize>,
    pub a: String,
    pub b: String,
    /// Each pair follows a source road segment, in world coordinates.
    pub segments: Vec<[[f32; 3]; 2]>,
    pub triangles: Vec<[[f32; 3]; 3]>,
}
fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}
fn path(graph: &[Vec<(usize, usize, f32)>], start: usize, end: usize) -> Option<Vec<usize>> {
    let mut costs = vec![u64::MAX; graph.len()];
    let mut previous = vec![None; graph.len()];
    let mut heap = BinaryHeap::new();
    costs[start] = 0;
    heap.push(std::cmp::Reverse((0u64, start)));
    while let Some(std::cmp::Reverse((cost, node))) = heap.pop() {
        if cost != costs[node] {
            continue;
        }
        if node == end {
            break;
        }
        for &(next, edge, length) in &graph[node] {
            let candidate = cost + (length * 1000.).ceil().max(1.) as u64;
            if candidate < costs[next] {
                costs[next] = candidate;
                previous[next] = Some((node, edge));
                heap.push(std::cmp::Reverse((candidate, next)));
            }
        }
    }
    if costs[end] == u64::MAX {
        return None;
    }
    let mut result = Vec::new();
    let mut at = end;
    while at != start {
        let (node, edge) = previous[at]?;
        result.push(edge);
        at = node;
    }
    result.reverse();
    Some(result)
}
pub fn bake(map: &Map, real: Option<&RealCity>, roads: &[RoadSegment]) -> StreetRoutes {
    bake_with_positions(map, real, roads, &BTreeMap::new())
}

/// Bake routes using host-supplied endpoint positions in map coordinates.
/// Nodes absent from `positions` use their map position.
pub fn bake_with_positions(
    map: &Map,
    real: Option<&RealCity>,
    roads: &[RoadSegment],
    positions: &BTreeMap<String, [f32; 2]>,
) -> StreetRoutes {
    if let Some(nav) = &map.navigation {
        let mut result = StreetRoutes::default();
        let elevation = |p| real.map_or(0., |r| r.elevation(p));
        for road in &nav.roads {
            let count = if road.bridge {
                1
            } else {
                (distance(road.a, road.b) / real.map_or(12., |r| r.step))
                    .ceil()
                    .max(1.) as usize
            };
            let at = |i: usize| {
                let t = i as f32 / count as f32;
                [
                    road.a[0] + (road.b[0] - road.a[0]) * t,
                    road.a[1] + (road.b[1] - road.a[1]) * t,
                ]
            };
            let mut geometry = StreetGeometry {
                stops: Vec::new(),
                segments: Vec::new(),
                triangles: Vec::new(),
            };
            for i in 0..count {
                let a = at(i);
                let b = at(i + 1);
                geometry.segments.push([
                    [a[0], -a[1], elevation(a) + crate::roads::SURFACE_HEIGHT + 0.6],
                    [b[0], -b[1], elevation(b) + crate::roads::SURFACE_HEIGHT + 0.6],
                ]);
                for mut triangle in crate::roads::road_triangles_with_caps(
                    &RoadSegment {
                        a,
                        b,
                        width: road.width,
                    },
                    4,
                ) {
                    for p in &mut triangle {
                        p[2] = elevation([p[0], -p[1]]) + crate::roads::SURFACE_HEIGHT + 0.6;
                    }
                    geometry.triangles.push(triangle);
                }
            }
            result.shared.push(geometry);
        }
        result.links = nav
            .routes
            .iter()
            .map(|r| StreetLink {
                a: r.a.clone(),
                b: r.b.clone(),
                indices: r.roads.clone(),
                segments: Vec::new(),
                triangles: Vec::new(),
            })
            .collect();
        if let Some(transit) = &nav.transit {
            result.transit_journeys = transit.journeys.clone();
            for ride in &transit.rides {
                let mut geometry = StreetGeometry {
                    segments: Vec::new(),
                    triangles: Vec::new(),
                    stops: [ride.from_access, ride.to_access]
                        .into_iter()
                        .map(|p| [p[0], -p[1], elevation(p) + crate::roads::SURFACE_HEIGHT + 0.8])
                        .collect(),
                };
                for pair in ride.points.windows(2) {
                    let count = (distance(pair[0], pair[1]) / 12.).ceil().max(1.) as usize;
                    let at = |i: usize| {
                        let t = i as f32 / count as f32;
                        [
                            pair[0][0] + (pair[1][0] - pair[0][0]) * t,
                            pair[0][1] + (pair[1][1] - pair[0][1]) * t,
                        ]
                    };
                    for i in 0..count {
                        let a = at(i);
                        let b = at(i + 1);
                        geometry.segments.push([
                            [a[0], -a[1], elevation(a) + crate::roads::SURFACE_HEIGHT + 0.8],
                            [b[0], -b[1], elevation(b) + crate::roads::SURFACE_HEIGHT + 0.8],
                        ]);
                        for mut triangle in crate::roads::road_triangles_with_caps(
                            &RoadSegment { a, b, width: 3. },
                            4,
                        ) {
                            for p in &mut triangle {
                                p[2] = elevation([p[0], -p[1]]) + crate::roads::SURFACE_HEIGHT + 0.8;
                            }
                            geometry.triangles.push(triangle);
                        }
                    }
                }
                result.transit_rides.push(geometry);
            }
        }
        return result;
    }
    let mut points = Vec::new();
    let mut ids = BTreeMap::new();
    let mut graph: Vec<Vec<(usize, usize, f32)>> = Vec::new();
    for (edge, road) in roads.iter().enumerate() {
        let mut ends = [0; 2];
        for (i, p) in [road.a, road.b].into_iter().enumerate() {
            let key = ((p[0] * 1000.).round() as i64, (p[1] * 1000.).round() as i64);
            ends[i] = *ids.entry(key).or_insert_with(|| {
                let id = points.len();
                points.push(p);
                graph.push(Vec::new());
                id
            });
        }
        let length = distance(road.a, road.b);
        graph[ends[0]].push((ends[1], edge, length));
        graph[ends[1]].push((ends[0], edge, length));
    }
    let snap = |id: &str| -> Option<usize> {
        let node = map.node(id)?;
        let p = positions.get(id).copied().unwrap_or(node.pos);
        points
            .iter()
            .enumerate()
            .map(|(i, q)| (i, distance(p, *q)))
            .filter(|(_, d)| *d <= 60.)
            .min_by(|a, b| a.1.total_cmp(&b.1))
            .map(|(i, _)| i)
    };
    let mut result = StreetRoutes::default();
    for edge in &map.edges {
        let Some((a, b)) = snap(&edge.a).zip(snap(&edge.b)) else {
            continue;
        };
        let Some(route) = path(&graph, a, b) else {
            continue;
        };
        if route.is_empty() {
            continue;
        }
        let mut link = StreetLink {
            indices: Vec::new(),
            a: edge.a.clone(),
            b: edge.b.clone(),
            segments: Vec::new(),
            triangles: Vec::new(),
        };
        let elevation = |p| real.map_or(0., |r| r.elevation(p));
        for index in route {
            let road = &roads[index];
            link.segments.push([
                [road.a[0], -road.a[1], elevation(road.a) + crate::roads::SURFACE_HEIGHT + 0.6],
                [road.b[0], -road.b[1], elevation(road.b) + crate::roads::SURFACE_HEIGHT + 0.6],
            ]);
            let ribbon = RoadSegment {
                a: road.a,
                b: road.b,
                width: road.width.min(7.).max(2.),
            };
            for mut triangle in crate::roads::road_triangles_with_caps(&ribbon, 4) {
                for p in &mut triangle {
                    p[2] = elevation([p[0], -p[1]]) + crate::roads::SURFACE_HEIGHT + 0.6;
                }
                link.triangles.push(triangle);
            }
        }
        result.links.push(link);
    }
    result
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    #[ignore = "requires OVERWORLD_CITY_FIXTURES"]
    fn baked_preview_uses_source_bends_and_omits_unsnappable_stops() {
        let map = crate::fixtures::map();
        let mut map = map;
        map.navigation = None;
        map.edges.truncate(1);
        let a = map.edges[0].a.clone();
        let b = map.edges[0].b.clone();
        map.nodes.iter_mut().find(|n| n.id == a).unwrap().pos = [0., 0.];
        map.nodes.iter_mut().find(|n| n.id == b).unwrap().pos = [200., 200.];
        let roads = [
            RoadSegment {
                a: [0., 0.],
                b: [200., 0.],
                width: 4.,
            },
            RoadSegment {
                a: [200., 0.],
                b: [200., 200.],
                width: 4.,
            },
        ];
        let preview = bake(&map, None, &roads);
        assert_eq!(preview.links.len(), 1);
        assert_eq!(
            preview.links[0].segments,
            vec![
                [[0., 0., crate::roads::SURFACE_HEIGHT + 0.6], [200., 0., crate::roads::SURFACE_HEIGHT + 0.6]],
                [[200., 0., crate::roads::SURFACE_HEIGHT + 0.6], [200., -200., crate::roads::SURFACE_HEIGHT + 0.6]]
            ]
        );
        assert!(!preview.links[0].triangles.is_empty());
        map.nodes.iter_mut().find(|n| n.id == b).unwrap().pos = [2000., 2000.];
        assert!(bake(&map, None, &roads).links.is_empty());
        let positions = BTreeMap::from([(b, [200., 200.])]);
        let overridden = bake_with_positions(&map, None, &roads, &positions);
        assert_eq!(overridden.links[0].segments, preview.links[0].segments);
    }
    #[test]
    fn shortest_streets_follow_bends_and_reject_disconnected_components() {
        let graph = vec![
            vec![(1, 0, 2.), (2, 2, 20.)],
            vec![(0, 0, 2.), (2, 1, 3.)],
            vec![(1, 1, 3.), (0, 2, 20.)],
            vec![],
        ];
        assert_eq!(path(&graph, 0, 2), Some(vec![0, 1]));
        assert_eq!(path(&graph, 2, 0), Some(vec![1, 0]));
        assert_eq!(path(&graph, 0, 3), None);
    }
}
