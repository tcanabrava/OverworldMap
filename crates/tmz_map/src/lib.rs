//! A city graph of places, edges, districts, rivers, and optional street and
//! transit data. The graph, movement queries, and JSON data types are independent
//! of the renderer.
//!
//! Deserialize a [`City`] and call `Map::from(city)` to build a queryable
//! [`Map`]. If you deserialize a `Map` directly, call [`Map::build`] with
//! `None` to initialize its lookups before querying.
//!
//! Use [`Map::node`] to find a place by ID and [`Map::distances`] for movement
//! costs from a place. Use [`Map::distance_metres`] to query distances from
//! the optional physical navigation data.
//!
//! ```
//! use tmz_map::{City, Map};
//!
//! let city: City = serde_json::from_str(r#"{
//!     "id": "harbor",
//!     "name": "Harbor",
//!     "nodes": [
//!         {"id": "dock", "name": "Dock", "type": "place", "pos": [0, 0]},
//!         {"id": "market", "name": "Market", "type": "place", "pos": [24, 10]}
//!     ],
//!     "edges": [["dock", "market"]]
//! }"#)?;
//! let map = Map::from(city);
//! assert_eq!(map.distances("dock").get("market"), Some(&1));
//! # Ok::<(), serde_json::Error>(())
//! ```

pub mod camera;
pub mod route;

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, VecDeque};

#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct MapNode {
    pub id: String,
    pub name: String,
    #[serde(rename = "type")]
    pub kind: String,
    /// Position in map units.
    pub pos: [f32; 2],
    #[serde(default)]
    pub building: Option<BuildingSite>,
    /// Neighbourhood this node belongs to (for labels and grouping).
    #[serde(default)]
    pub district: Option<String>,
    /// Ground kept clear for a building the game supplies (a castle, a
    /// temple, a launch pad), instead of generated blocks.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub landmark: Option<Landmark>,
}

/// A clear, paved circle around a node, for a model the game places there.
#[derive(Debug, Clone, Copy, PartialEq, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Landmark {
    /// Radius in map units.
    pub radius: f32,
    /// How tall the model is, in map units, so pieces and labels on the
    /// navigation plane clear it.
    #[serde(default)]
    pub height: f32,
}

/// A selected real footprint with an estimated, street-connected access point.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct BuildingSite {
    pub osm_id: String,
    pub rings: Vec<Vec<[f32; 2]>>,
    pub access: [f32; 2],
    pub access_distance_m: u32,
    #[serde(default)]
    pub access_kind: String,
    #[serde(default)]
    pub entrance_osm_id: Option<String>,
    #[serde(default)]
    pub street_way_id: u64,
    #[serde(default)]
    pub roof_z: f32,
    #[serde(default)]
    pub access_z: f32,
    pub fictional: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisitRoad {
    pub a: [f32; 2],
    pub b: [f32; 2],
    pub width: f32,
    pub bridge: bool,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VisitRoute {
    pub a: String,
    pub b: String,
    pub roads: Vec<usize>,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TravelMode {
    #[default]
    Walk,
    Transit,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransitRide {
    pub line: String,
    pub mode: String,
    pub osm_relation: u64,
    pub points: Vec<[f32; 2]>,
    pub metres: u32,
    #[serde(default)]
    pub from_stop: String,
    #[serde(default)]
    pub to_stop: String,
    #[serde(default)]
    pub from_access: [f32; 2],
    #[serde(default)]
    pub to_access: [f32; 2],
}
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum TransitLeg {
    Walk { roads: Vec<usize> },
    Ride { rides: Vec<usize> },
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransitJourney {
    pub a: String,
    pub b: String,
    pub effort_m: u32,
    pub walk_m: u32,
    pub ride_m: u32,
    pub boardings: u32,
    pub legs: Vec<TransitLeg>,
}
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TransitNetwork {
    pub boarding_effort_m: u32,
    pub ride_distance_divisor: u32,
    pub rides: Vec<TransitRide>,
    pub journeys: Vec<TransitJourney>,
}

/// Offline distances and shared geometry routes between building access points.
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CityNavigation {
    #[serde(default)]
    pub transit: Option<TransitNetwork>,
    pub seed: u64,
    pub difficulty: String,
    pub metres_per_point: u32,
    pub map_units_per_metre: f32,
    pub distances_m: BTreeMap<String, BTreeMap<String, u32>>,
    pub roads: Vec<VisitRoad>,
    pub routes: Vec<VisitRoute>,
}

/// A neighbourhood label drawn on the map.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct District {
    pub id: String,
    pub name: String,
    pub pos: [f32; 2],
    /// Building style for the terrain: `old_town`, `urban`, `towers`,
    /// `suburb` or `village`.
    #[serde(default)]
    pub style: Option<String>,
}

/// A river drawn on the terrain, as a polyline in map coordinates.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct River {
    pub name: String,
    pub points: Vec<[f32; 2]>,
}

/// A round area on the terrain: `forest` or `park`.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Area {
    pub kind: String,
    pub pos: [f32; 2],
    pub radius: f32,
}

/// How an edge is travelled. Purely visual for now: every edge is one step.
#[derive(Debug, Clone, Copy, Deserialize, PartialEq, Eq, Default, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum EdgeKind {
    #[default]
    Walk,
    Bus,
    Tram,
    Train,
}

/// `["a", "b"]` or `["a", "b", "bus"]` in JSON.
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(try_from = "Vec<String>")]
pub struct Edge {
    pub a: String,
    pub b: String,
    pub kind: EdgeKind,
}

impl TryFrom<Vec<String>> for Edge {
    type Error = String;
    fn try_from(v: Vec<String>) -> Result<Self, String> {
        let kind = match v.get(2).map(String::as_str) {
            None | Some("walk") => EdgeKind::Walk,
            Some("bus") => EdgeKind::Bus,
            Some("tram") => EdgeKind::Tram,
            Some("train") => EdgeKind::Train,
            Some(other) => {
                return Err(format!(
                    "unknown edge kind '{other}' (walk, bus, tram, train)"
                ));
            }
        };
        match v.len() {
            2 | 3 => Ok(Edge {
                a: v[0].clone(),
                b: v[1].clone(),
                kind,
            }),
            _ => Err(format!("an edge is [a, b] or [a, b, kind], got {v:?}")),
        }
    }
}

/// A city graph shared by several season maps (`cities/<id>.json`).
#[derive(Debug, Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct City {
    #[serde(default)]
    pub navigation: Option<CityNavigation>,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub districts: Vec<District>,
    #[serde(default)]
    pub rivers: Vec<River>,
    #[serde(default)]
    pub areas: Vec<Area>,
    pub nodes: Vec<MapNode>,
    pub edges: Vec<Edge>,
}

/// A playable graph: a [`City`] (or several merged) plus lookup tables.
///
/// Build one with `Map::from(city)`, or deserialize it and call
/// [`Map::build`] once before using the lookups.
#[derive(Debug, Clone, Default, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Map {
    #[serde(default)]
    pub navigation: Option<CityNavigation>,
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub nodes: Vec<MapNode>,
    #[serde(default)]
    pub edges: Vec<Edge>,
    #[serde(default)]
    pub districts: Vec<District>,
    #[serde(default)]
    pub rivers: Vec<River>,
    #[serde(default)]
    pub areas: Vec<Area>,
    /// Id of the city [`Map::build`] put under this map, if any.
    #[serde(default)]
    pub base_city: Option<String>,
    /// Built by [`Map::build`] from `edges`.
    #[serde(skip)]
    pub adjacency: BTreeMap<String, Vec<String>>,
    #[serde(skip)]
    index: BTreeMap<String, usize>,
    /// `adjacency` by node index, for fast path finding.
    #[serde(skip)]
    adj_index: Vec<Vec<usize>>,
}

impl From<City> for Map {
    fn from(city: City) -> Self {
        let mut map = Map {
            navigation: city.navigation,
            id: city.id,
            name: city.name,
            nodes: city.nodes,
            edges: city.edges,
            districts: city.districts,
            rivers: city.rivers,
            areas: city.areas,
            ..Default::default()
        };
        map.build(None);
        map
    }
}

impl Map {
    /// The node with this ID.
    pub fn node(&self, id: &str) -> Option<&MapNode> {
        self.index.get(id).map(|i| &self.nodes[*i])
    }

    /// Puts `city` (if any) under this map's own nodes and edges, keeping
    /// the map's id and name, and builds the lookup tables.
    pub fn build(&mut self, city: Option<City>) {
        if let Some(city) = city {
            self.base_city = Some(city.id);
            self.navigation = city.navigation;
            let mut nodes = city.nodes;
            nodes.append(&mut self.nodes);
            self.nodes = nodes;
            let mut edges = city.edges;
            edges.append(&mut self.edges);
            self.edges = edges;
            let mut districts = city.districts;
            districts.append(&mut self.districts);
            self.districts = districts;
            let mut rivers = city.rivers;
            rivers.append(&mut self.rivers);
            self.rivers = rivers;
            let mut areas = city.areas;
            areas.append(&mut self.areas);
            self.areas = areas;
        }
        self.index = self
            .nodes
            .iter()
            .enumerate()
            .map(|(i, n)| (n.id.clone(), i))
            .collect();
        self.adjacency.clear();
        for e in &self.edges {
            self.adjacency
                .entry(e.a.clone())
                .or_default()
                .push(e.b.clone());
            self.adjacency
                .entry(e.b.clone())
                .or_default()
                .push(e.a.clone());
        }
        for list in self.adjacency.values_mut() {
            list.sort();
            list.dedup();
        }
        self.adj_index = self
            .nodes
            .iter()
            .map(|n| {
                self.neighbours(&n.id)
                    .iter()
                    .filter_map(|m| self.index.get(m).copied())
                    .collect()
            })
            .collect();
    }

    /// Nodes one edge away from `id`.
    pub fn neighbours(&self, id: &str) -> &[String] {
        self.adjacency.get(id).map(Vec::as_slice).unwrap_or(&[])
    }

    /// The baked transit journey from `from` to `to`, if the city has one.
    pub fn transit_journey(&self, from: &str, to: &str) -> Option<&TransitJourney> {
        self.navigation
            .as_ref()?
            .transit
            .as_ref()?
            .journeys
            .iter()
            .find(|j| j.a == from && j.b == to)
    }
    /// Whether the navigation data includes any transit journeys.
    pub fn has_transit(&self) -> bool {
        self.navigation
            .as_ref()
            .and_then(|n| n.transit.as_ref())
            .is_some_and(|t| !t.journeys.is_empty())
    }
    /// Walking distance in metres, from the optional navigation data.
    pub fn distance_metres(&self, from: &str, to: &str) -> Option<u32> {
        self.navigation
            .as_ref()?
            .distances_m
            .get(from)?
            .get(to)
            .copied()
    }
    /// The word for `count` units of [`Map::distances`]: movement points
    /// with navigation data, stops without.
    pub fn movement_unit(&self, count: u32) -> &'static str {
        match (self.navigation.is_some(), count == 1) {
            (true, true) => "movement point",
            (true, false) => "movement points",
            (false, true) => "stop",
            (false, false) => "stops",
        }
    }
    /// Movement cost from `from` to every reachable node: movement points
    /// from the navigation data if present, otherwise [`Map::hops`].
    pub fn distances(&self, from: &str) -> BTreeMap<String, u32> {
        if let Some(nav) = &self.navigation {
            return nav
                .distances_m
                .get(from)
                .into_iter()
                .flat_map(|row| row.iter())
                .map(|(id, metres)| (id.clone(), metres.div_ceil(nav.metres_per_point.max(1))))
                .collect();
        }
        self.hops(from)
    }
    /// Number of edges from `from` to every node connected to it.
    pub fn hops(&self, from: &str) -> BTreeMap<String, u32> {
        let Some(&start) = self.index.get(from) else {
            return BTreeMap::new();
        };
        let mut dist = vec![u32::MAX; self.nodes.len()];
        let mut queue = VecDeque::from([start]);
        dist[start] = 0;
        while let Some(n) = queue.pop_front() {
            for &m in &self.adj_index[n] {
                if dist[m] == u32::MAX {
                    dist[m] = dist[n] + 1;
                    queue.push_back(m);
                }
            }
        }
        dist.iter()
            .enumerate()
            .filter(|(_, d)| **d != u32::MAX)
            .map(|(i, d)| (self.nodes[i].id.clone(), *d))
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str) -> MapNode {
        MapNode {
            id: id.into(),
            name: id.to_uppercase(),
            kind: "place".into(),
            pos: [0., 0.],
            building: None,
            district: None,
            landmark: None,
        }
    }

    fn edge(a: &str, b: &str) -> Edge {
        Edge::try_from(vec![a.to_string(), b.to_string()]).unwrap()
    }

    fn city(id: &str, nodes: &[&str], edges: &[(&str, &str)]) -> City {
        City {
            navigation: None,
            id: id.into(),
            name: id.into(),
            districts: vec![],
            rivers: vec![],
            areas: vec![],
            nodes: nodes.iter().map(|n| node(n)).collect(),
            edges: edges.iter().map(|(a, b)| edge(a, b)).collect(),
        }
    }

    #[test]
    fn hops_follow_edges_and_skip_unreachable_nodes() {
        let map = Map::from(city("line", &["a", "b", "c", "island"], &[("a", "b"), ("b", "c")]));
        assert_eq!(map.neighbours("b"), ["a", "c"]);
        let hops = map.hops("a");
        assert_eq!(hops["a"], 0);
        assert_eq!(hops["c"], 2);
        assert!(!hops.contains_key("island"));
        assert_eq!(map.distances("a"), hops);
        assert!(map.hops("nowhere").is_empty());
    }

    #[test]
    fn build_puts_a_city_under_the_maps_own_nodes() {
        let mut map = Map::from(city("chapter", &["extra"], &[("extra", "a")]));
        map.build(Some(city("town", &["a", "b"], &[("a", "b")])));
        assert_eq!(map.id, "chapter");
        assert_eq!(map.base_city.as_deref(), Some("town"));
        assert_eq!(map.nodes.len(), 3);
        assert_eq!(map.hops("extra")["b"], 2);
        assert!(map.node("b").is_some());
    }

    #[test]
    fn edges_parse_an_optional_kind() {
        let e: Edge = serde_json::from_str(r#"["a", "b", "tram"]"#).unwrap();
        assert_eq!(e.kind, EdgeKind::Tram);
        assert!(serde_json::from_str::<Edge>(r#"["a", "b", "boat"]"#).is_err());
        assert!(serde_json::from_str::<Edge>(r#"["a"]"#).is_err());
    }
}
