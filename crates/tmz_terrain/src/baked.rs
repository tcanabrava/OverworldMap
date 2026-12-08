//! Build-time city assets. No generation or triangulation is needed to load them.
use crate::{Cell, Season, Shade, Style, cell_color};
use tmz_map::Map;
use std::{
    collections::{BTreeMap, HashMap},
    io::{Read, Write},
};

pub const CITY_SEED: u64 = 1867;
/// Palette entry of window panes in building meshes. Hosts can light them
/// at night.
pub const WINDOW_PALETTE: u8 = crate::massing::WINDOW_PALETTE;
// Keep batch bounds local so camera and shadow frusta can reject entire neighborhoods.
const GEOMETRY_TILE_SIZE: f32 = 512.;
const GEOMETRY_BATCH_LIMIT: usize = 512;

fn geometry_tile(points: impl Iterator<Item = [f32; 2]>) -> (i32, i32) {
    let mut min = [f32::INFINITY; 2];
    let mut max = [f32::NEG_INFINITY; 2];
    for point in points {
        for axis in 0..2 {
            min[axis] = min[axis].min(point[axis]);
            max[axis] = max[axis].max(point[axis]);
        }
    }
    let tile = |axis: usize| (((min[axis] + max[axis]) * 0.5) / GEOMETRY_TILE_SIZE).floor() as i32;
    (tile(0), tile(1))
}

const SEASONS: [Season; 4] = [
    Season::Summer,
    Season::Autumn,
    Season::Winter,
    Season::Spring,
];
/// Fingerprint only geometry inputs, so all seasons can share one baked city.
/// Custom data must be baked with the same inputs rather than silently using stale geometry.
pub fn map_fingerprint(map: &Map) -> u64 {
    let nodes: Vec<_> = map
        .nodes
        .iter()
        .map(|node| (&node.id, node.pos, &node.kind, &node.district))
        .collect();
    let districts: Vec<_> = map
        .districts
        .iter()
        .map(|district| (&district.id, &district.style))
        .collect();
    let rivers: Vec<_> = map.rivers.iter().map(|river| &river.points).collect();
    let input = format!(
        "{:?}{:?}{:?}{:?}{:?}{:?}",
        nodes, map.edges, districts, rivers, map.areas, map.navigation
    );
    input.bytes().fold(0xcbf29ce484222325, |hash, byte| {
        (hash ^ byte as u64).wrapping_mul(0x100000001b3)
    })
}

pub struct BakedMesh {
    /// Road indices. Building spans address a non-indexed vertex stream.
    pub indices: Vec<u16>,
    pub buildings: Vec<(u32, u32)>,
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub palette: Vec<u8>,
}
pub struct GroundMesh {
    pub positions: Vec<[f32; 3]>,
    pub normals: Vec<[f32; 3]>,
    pub uvs: Vec<[f32; 2]>,
    pub indices: Vec<u32>,
}
/// A named point on the baked ground.
pub struct BakedPlace {
    /// The map node's id, or the real-world place's. Empty in bakes older
    /// than `HTCITY10`.
    pub id: String,
    pub name: String,
    pub kind: String,
    /// World position (x east, y north), 2 units above the ground. Buildings
    /// can be taller: stand markers at `navigation_height` to keep them in
    /// sight.
    pub position: [f32; 3],
}
pub struct BakedCity {
    pub water: crate::water::WaterMesh,
    pub water_mask: Vec<u8>,
    pub streets: crate::street_routes::StreetRoutes,
    /// Procedural cities: one place per map node, where the node was baked
    /// (after any position overrides). Real geography
    /// ([`bake_city_with_sources`]): its named points of interest.
    pub places: Vec<BakedPlace>,
    pub ground_mesh: GroundMesh,
    pub trees: Vec<crate::forest::Tree>,
    pub navigation_height: f32,
    pub width: u32,
    pub height: u32,
    pub centre: [f32; 2],
    pub size: [f32; 2],
    pub ground: Vec<u8>,
    /// One [`crate::Surface`] byte per ground texel.
    pub surface: Vec<u8>,
    pub meshes: Vec<BakedMesh>,
    /// Field shapes over the ground, for procedural cities.
    pub fields: Option<BakedFields>,
}

/// Fields drawn sharp by the renderer instead of from ground texels. The
/// ground then holds each field's plain colour; hedges, tracks and furrows
/// come from here.
pub struct BakedFields {
    /// Per ground texel: 0, or 1 + the index of the field drawing it.
    pub ids: Vec<u32>,
    /// Street-grid coordinates `(u, v)` on a `lattice[0]` x `lattice[1]`
    /// lattice, one node every `step` ground texels, row by row. Bilinearly
    /// interpolated at (texel coordinates / `step`), clamped to the lattice,
    /// they tell exactly where a point lies in its field.
    pub uv: Vec<[f32; 2]>,
    pub lattice: [u32; 2],
    pub step: u32,
    /// Two entries per field: its rectangle `(u0, v0, u1, v1)` in grid
    /// coordinates, then `(flags, furrow period in map units, 0, 0)`. Flags:
    /// 1 hedge along the `u0` and `v0` edges, 2 track along `u0`, 4 track
    /// along `v0`, 8 furrows, 16 furrows along `u`.
    pub table: Vec<[f32; 4]>,
}

/// All expensive work is performed by the Cargo build script.
pub fn bake_city(map: &Map) -> Vec<u8> {
    bake_city_with_sources(map, None)
}

pub fn bake_city_with_sources(map: &Map, real: Option<&crate::real::RealCity>) -> Vec<u8> {
    bake_city_with_positions(map, real, &std::collections::BTreeMap::new())
}

/// Bake a geographic crop for a viewer without a gameplay graph.
pub fn bake_geography(real: &crate::real::RealCity) -> Vec<u8> {
    bake_city_with_sources(&Map::default(), Some(real))
}

/// Bake a city with host-supplied street endpoint overrides in map coordinates.
pub fn bake_city_with_positions(
    map: &Map,
    real: Option<&crate::real::RealCity>,
    positions: &std::collections::BTreeMap<String, [f32; 2]>,
) -> Vec<u8> {
    // Procedural buildings come as shapes (`massing`); real ones as
    // footprints to extrude.
    let (terrain, massings, fields) = match real {
        Some(real) => (real.terrain(), Vec::new(), None),
        None => {
            let (terrain, massings, fields) = crate::generate_city(map, CITY_SEED);
            (terrain, massings, Some(fields))
        }
    };
    // With field shapes, the ground holds each field's plain colour and the
    // view draws hedges, tracks and furrows on top.
    let ground_cells = fields.as_ref().map_or(&terrain.cells, |fields| &fields.under);
    let buildings: Vec<_> = match real {
        Some(real) => real.footprints(),
        None => massings.iter().map(|m| (m.footprint(0), m.palette)).collect(),
    };
    let elevation = |p| real.map_or(0., |real| real.elevation(p));
    let foundation = |building: &crate::BuildingFootprint| {
        building
            .rings
            .iter()
            .flatten()
            .map(|p| elevation(*p))
            .fold(0., f32::max)
    };
    let navigation_height = buildings
        .iter()
        .map(|(building, _)| foundation(building) + building.height + 12.)
        .fold(130., f32::max);
    let navigation_height = real.map_or(navigation_height, |real| {
        real.heights_m
            .iter()
            .map(|h| (h - real.datum_m) * real.vertical_scale + 12.)
            .fold(navigation_height, f32::max)
    });
    let trees = crate::forest::plant(&terrain, real, &buildings);
    let navigation_height = trees.iter().fold(navigation_height, |height, tree| {
        height.max(tree.position[2] + tree.height() + 12.)
    });
    let ground_mesh = ground_mesh(&terrain, real);
    let mut out = b"HTCITY10".to_vec();
    write_u32(&mut out, terrain.width as u32);
    write_u32(&mut out, terrain.height as u32);
    for value in terrain.centre().into_iter().chain(terrain.size()) {
        write_f32(&mut out, value);
    }
    write_f32(&mut out, navigation_height);
    write_u32(&mut out, ground_mesh.positions.len() as u32);
    for i in 0..ground_mesh.positions.len() {
        for value in ground_mesh.positions[i]
            .into_iter()
            .chain(ground_mesh.normals[i])
            .chain(ground_mesh.uvs[i])
        {
            write_f32(&mut out, value);
        }
    }
    write_u32(&mut out, ground_mesh.indices.len() as u32);
    for index in ground_mesh.indices {
        write_u32(&mut out, index);
    }
    // Pre-render each seasonal ground and compress flat colors losslessly.
    for season in SEASONS {
        let pixels = crate::render::ground_of(ground_cells, season);
        let mut runs = Vec::new();
        let mut i = 0;
        while i < pixels.len() {
            let pixel = &pixels[i..i + 4];
            let mut end = i + 4;
            while end < pixels.len() && pixels[end..end + 4] == *pixel {
                end += 4;
            }
            write_u32(&mut runs, ((end - i) / 4) as u32);
            runs.extend_from_slice(pixel);
            i = end;
        }
        write_u32(&mut out, runs.len() as u32);
        out.extend(runs);
    }
    // One season-independent surface byte per texel, run-length encoded.
    let surface = crate::render::surface_of(ground_cells);
    let mut runs = Vec::new();
    let mut i = 0;
    while i < surface.len() {
        let end = surface[i..]
            .iter()
            .position(|s| *s != surface[i])
            .map_or(surface.len(), |n| i + n);
        write_u32(&mut runs, (end - i) as u32);
        runs.push(surface[i]);
        i = end;
    }
    write_u32(&mut out, runs.len() as u32);
    out.extend(runs);
    let roads: Vec<_> = match real {
        Some(real) => real
            .roads
            .iter()
            .map(|road| {
                let length = crate::geom::dist2(road.a, road.b).sqrt();
                let pieces = if road.bridge {
                    1
                } else {
                    (length / real.step).ceil().max(1.) as usize
                };
                (
                    crate::roads::RoadSegment {
                        a: road.a,
                        b: road.b,
                        width: road.width,
                    },
                    pieces,
                    4,
                    road.bridge,
                )
            })
            .collect(),
        None => crate::roads::road_segments(map, &terrain, CITY_SEED)
            .into_iter()
            .map(|road| (road, 1, 8, false))
            .collect(),
    };
    let mut building_tiles: BTreeMap<_, Vec<_>> = BTreeMap::new();
    for (index, entry) in buildings.iter().enumerate() {
        let tile = geometry_tile(entry.0.rings.iter().flatten().copied());
        building_tiles.entry(tile).or_default().push((index, entry));
    }
    // Place each elevation piece in the tile containing its midpoint.
    // Real road ends share a junction patch. Free ends keep their rounded caps.
    enum RoadPart<'a> {
        Piece(&'a crate::roads::RoadSegment, [[f32; 2]; 2], [usize; 2]),
        Join(Vec<[[f32; 3]; 3]>),
    }
    let junctions = if real.is_some() {
        crate::roads::junctions(roads.iter().map(|(road, _, _, bridge)| (road, *bridge)))
    } else {
        BTreeMap::new()
    };
    let mut road_tiles: BTreeMap<_, Vec<_>> = BTreeMap::new();
    let mut segmented_roads = Vec::new();
    for (road, pieces, cap_faces, bridge) in &roads {
        let point = |i: usize| {
            if i == 0 {
                return road.a;
            }
            if i == *pieces {
                return road.b;
            }
            let t = i as f32 / *pieces as f32;
            std::array::from_fn(|axis| road.a[axis] + (road.b[axis] - road.a[axis]) * t)
        };
        for i in 0..*pieces {
            let points = [point(i), point(i + 1)];
            segmented_roads.push(crate::roads::RoadSegment {
                a: points[0],
                b: points[1],
                width: road.width,
            });
            let endpoint_cap = |p| {
                if junctions
                    .get(&crate::roads::endpoint_key(p, *bridge))
                    .is_some_and(crate::roads::Junction::joined)
                {
                    0
                } else {
                    *cap_faces
                }
            };
            let caps = [
                if i == 0 { endpoint_cap(road.a) } else { 0 },
                if i + 1 == *pieces {
                    endpoint_cap(road.b)
                } else {
                    0
                },
            ];
            let tile = geometry_tile(points.into_iter());
            road_tiles
                .entry(tile)
                .or_default()
                .push(RoadPart::Piece(road, points, caps));
        }
    }
    for (&(point, _), junction) in &junctions {
        let triangles: Vec<_> = junction.triangles().collect();
        if !triangles.is_empty() {
            let tile = geometry_tile(std::iter::once(point.map(f32::from_bits)));
            road_tiles
                .entry(tile)
                .or_default()
                .push(RoadPart::Join(triangles));
        }
    }
    let batches = |len: usize| len.div_ceil(GEOMETRY_BATCH_LIMIT);
    let building_batches: usize = building_tiles
        .values()
        .map(|tile| batches(tile.len()))
        .sum();
    // Shared joins have fewer vertices than capped ribbons, so keep them
    // in the same tile batches without paying for a draw per group of joins.
    let road_batch_limit = if real.is_some() {
        GEOMETRY_BATCH_LIMIT * 2
    } else {
        GEOMETRY_BATCH_LIMIT
    };
    let road_batches: usize = road_tiles
        .values()
        .map(|tile| tile.len().div_ceil(road_batch_limit))
        .sum();
    write_u32(&mut out, (building_batches + road_batches) as u32);
    let mut triangulator = earcut::Earcut::new();
    let mut roof_indices = Vec::new();
    for batch in building_tiles
        .values()
        .flat_map(|tile| tile.chunks(GEOMETRY_BATCH_LIMIT))
    {
        let mut vertices = Vec::new();
        let mut spans = Vec::new();
        for &(index, (building, palette)) in batch {
            let start = vertices.len() as u32;
            if let Some(massing) = massings.get(index) {
                massing.mesh(&|p: [f32; 2]| elevation([p[0], -p[1]]), &mut vertices);
                spans.push((start, vertices.len() as u32));
                continue;
            }
            let palette = *palette;
            let base = foundation(building);
            for triangle in crate::footprint::building_roof_triangles(
                &building.rings,
                &mut triangulator,
                &mut roof_indices,
            ) {
                for p in triangle.into_iter().rev() {
                    vertices.push(([p[0], -p[1], base + building.height], [0., 0., 1.], palette));
                }
            }
            for ring in &building.rings {
                let walls = crate::footprint::wall_outline(ring, &elevation);
                for i in 0..walls.len() {
                    let (a, za) = walls[i];
                    let (b, zb) = walls[(i + 1) % walls.len()];
                    let dx = b[0] - a[0];
                    let dy = -(b[1] - a[1]);
                    let length = dx.hypot(dy);
                    if length <= f32::EPSILON {
                        continue;
                    }
                    let normal = [-dy / length, dx / length, 0.];
                    let corners = [
                        [a[0], -a[1], za - 0.2],
                        [a[0], -a[1], base + building.height],
                        [b[0], -b[1], base + building.height],
                        [b[0], -b[1], zb - 0.2],
                    ];
                    for index in [0, 1, 2, 0, 2, 3] {
                        vertices.push((corners[index], normal, palette + 1));
                    }
                }
            }
            spans.push((start, vertices.len() as u32));
        }
        write_u32(&mut out, spans.len() as u32);
        for (a, b) in spans {
            write_u32(&mut out, a);
            write_u32(&mut out, b);
        }
        write_u32(&mut out, vertices.len() as u32);
        for (position, normal, palette) in vertices {
            for value in position.into_iter().chain(normal) {
                write_f32(&mut out, value);
            }
            out.push(palette);
        }
    }
    for batch in road_tiles
        .values()
        .flat_map(|tile| tile.chunks(road_batch_limit))
    {
        write_u32(&mut out, 0); // No building spans.
        let mut lookup = HashMap::new();
        let mut positions = Vec::new();
        let mut indices = Vec::new();
        for part in batch {
            let ribbon;
            let triangles = match part {
                RoadPart::Piece(road, points, caps) => {
                    ribbon = crate::roads::road_piece_triangles(road, *points, *caps);
                    &ribbon
                }
                RoadPart::Join(triangles) => triangles,
            };
            for mut position in triangles.iter().flatten().copied() {
                position[2] += elevation([position[0], -position[1]]);
                let index = lookup.entry(position.map(f32::to_bits)).or_insert_with(|| {
                    let index = u16::try_from(positions.len()).expect("road batch fits in u16");
                    positions.push(position);
                    index
                });
                indices.push(*index);
            }
        }
        // All roads have the same upward normal and gray palette entry.
        write_u32(&mut out, positions.len() as u32);
        for position in positions {
            for value in position {
                write_f32(&mut out, value);
            }
        }
        write_u32(&mut out, indices.len() as u32);
        for index in indices {
            out.extend_from_slice(&index.to_le_bytes());
        }
    }
    let places: Vec<(&str, &str, &str, [f32; 2])> = match real {
        Some(real) => real
            .places
            .iter()
            .map(|place| (place.id.as_str(), place.name.as_str(), place.kind.as_str(), place.position))
            .collect(),
        None => map
            .nodes
            .iter()
            .map(|node| {
                let pos = positions.get(&node.id).copied().unwrap_or(node.pos);
                (node.id.as_str(), node.name.as_str(), node.kind.as_str(), pos)
            })
            .collect(),
    };
    write_u32(&mut out, places.len() as u32);
    for &(id, name, kind, position) in &places {
        for value in [position[0], -position[1], elevation(position) + 2.] {
            write_f32(&mut out, value);
        }
        for value in [id, name, kind] {
            write_u32(&mut out, value.len() as u32);
            out.extend_from_slice(value.as_bytes());
        }
    }
    let routes = crate::street_routes::bake_with_positions(map, real, &segmented_roads, positions);
    let routes = serde_json::to_vec(&routes).expect("street routes serialize");
    write_u32(&mut out, routes.len() as u32);
    out.extend(routes);

    let water = crate::water::bake(map, real);
    write_u32(&mut out, water.positions.len() as u32);
    for (p, n) in water.positions.iter().zip(&water.normals) {
        for value in p.iter().chain(n) {
            write_f32(&mut out, *value);
        }
    }
    for i in 0..160 * 160 {
        let x = (i % 160) * terrain.width / 160;
        let y = (i / 160) * terrain.height / 160;
        out.push(u8::from(matches!(
            terrain.cells[y * terrain.width + x],
            Cell::Water(_) | Cell::Bridge
        )));
    }
    write_u32(&mut out, trees.len() as u32);
    for tree in trees {
        for value in tree.position {
            write_f32(&mut out, value);
        }
        write_u32(&mut out, tree.variation);
    }
    match &fields {
        Some(fields) => {
            write_u32(&mut out, fields.fields.len() as u32);
            for field in &fields.fields {
                for value in field.rect {
                    write_f32(&mut out, value);
                }
                write_u32(&mut out, field.flags);
                write_f32(&mut out, field.period);
            }
            for id in &fields.ids {
                write_u32(&mut out, *id);
            }
            let (columns, rows, step, uv) = &fields.lattice;
            for value in [columns, rows, step] {
                write_u32(&mut out, *value as u32);
            }
            for value in uv.iter().flatten() {
                write_f32(&mut out, *value);
            }
        }
        None => write_u32(&mut out, 0),
    }
    let mut compressed = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    compressed.write_all(&out).expect("compress city");
    compressed.finish().expect("finish compressed city")
}

fn ground_mesh(terrain: &crate::Terrain, real: Option<&crate::real::RealCity>) -> GroundMesh {
    let (width, height, step) = real.map_or((2, 2, terrain.size()), |real| {
        (real.width, real.height, [real.step, real.step])
    });
    let mut mesh = GroundMesh {
        positions: Vec::new(),
        normals: Vec::new(),
        uvs: Vec::new(),
        indices: Vec::new(),
    };
    for y in 0..height {
        for x in 0..width {
            let p = [
                terrain.origin[0] + x as f32 * step[0],
                terrain.origin[1] + y as f32 * step[1],
            ];
            let z = real.map_or(0., |real| real.elevation(p));
            mesh.positions.push([p[0], -p[1], z]);
            let normal = real.map_or([0., 0., 1.], |real| {
                let dx = (real.elevation([p[0] + step[0] * 0.5, p[1]])
                    - real.elevation([p[0] - step[0] * 0.5, p[1]]))
                    / step[0];
                let dy = (real.elevation([p[0], p[1] + step[1] * 0.5])
                    - real.elevation([p[0], p[1] - step[1] * 0.5]))
                    / step[1];
                let length = (dx * dx + dy * dy + 1.).sqrt();
                [-dx / length, dy / length, 1. / length]
            });
            mesh.normals.push(normal);
            mesh.uvs.push([
                x as f32 / (width - 1) as f32,
                y as f32 / (height - 1) as f32,
            ]);
            if x + 1 < width && y + 1 < height {
                let a = (y * width + x) as u32;
                let b = a + 1;
                let c = a + width as u32;
                let d = c + 1;
                mesh.indices.extend([a, c, b, b, c, d]);
            }
        }
    }
    mesh
}

/// Read only the compressed header, without decoding city meshes (for scenario tooling).
pub fn load_city_bounds(bytes: &[u8]) -> Result<([f32; 2], [f32; 2]), String> {
    let mut header = [0u8; 32];
    if bytes.starts_with(&[0x1f, 0x8b]) {
        flate2::read::GzDecoder::new(bytes)
            .read_exact(&mut header)
            .map_err(|e| e.to_string())?;
    } else {
        header.copy_from_slice(bytes.get(..32).ok_or("truncated city header")?);
    }
    let mut reader = Reader(&header);
    if !matches!(reader.take(8)?, b"HTCITY07" | b"HTCITY08" | b"HTCITY09" | b"HTCITY10") {
        return Err("invalid city header".into());
    }
    reader.u32()?;
    reader.u32()?;
    let centre = [reader.f32()?, reader.f32()?];
    let size = [reader.f32()?, reader.f32()?];
    if centre.iter().chain(&size).any(|v| !v.is_finite()) || size.iter().any(|v| *v <= 0.) {
        return Err("invalid city bounds".into());
    }
    Ok((centre, size))
}

/// Decode baked vertices and the selected pre-rendered seasonal ground.
pub fn load_city(bytes: &[u8], season: Season) -> Result<BakedCity, String> {
    let mut decoded = Vec::new();
    let bytes = if bytes.starts_with(&[0x1f, 0x8b]) {
        flate2::read::GzDecoder::new(bytes)
            .read_to_end(&mut decoded)
            .map_err(|e| format!("invalid compressed city: {e}"))?;
        decoded.as_slice()
    } else {
        bytes
    };
    let mut reader = Reader(bytes);
    let (indexed_roads, has_trees, has_fields) = match reader.take(8)? {
        b"HTCITY07" => (false, false, false),
        b"HTCITY08" => (true, false, false),
        b"HTCITY09" => (true, true, false),
        b"HTCITY10" => (true, true, true),
        _ => return Err("invalid baked city version".into()),
    };
    let width = reader.u32()?;
    let height = reader.u32()?;
    let centre = [reader.f32()?, reader.f32()?];
    let size = [reader.f32()?, reader.f32()?];
    let navigation_height = reader.f32()?;
    let count = reader.u32()? as usize;
    if count > reader.0.len() / 32 {
        return Err("truncated ground mesh".into());
    }
    let mut ground_mesh = GroundMesh {
        positions: Vec::with_capacity(count),
        normals: Vec::with_capacity(count),
        uvs: Vec::with_capacity(count),
        indices: Vec::new(),
    };
    for _ in 0..count {
        ground_mesh
            .positions
            .push([reader.f32()?, reader.f32()?, reader.f32()?]);
        ground_mesh
            .normals
            .push([reader.f32()?, reader.f32()?, reader.f32()?]);
        ground_mesh.uvs.push([reader.f32()?, reader.f32()?]);
    }
    let indices = reader.u32()? as usize;
    if indices > reader.0.len() / 4 {
        return Err("truncated ground indices".into());
    }
    for _ in 0..indices {
        let index = reader.u32()?;
        if index as usize >= count {
            return Err("invalid ground index".into());
        }
        ground_mesh.indices.push(index);
    }
    let mut ground = Vec::new();
    for candidate in SEASONS {
        let length = reader.u32()? as usize;
        let mut runs = Reader(reader.take(length)?);
        if candidate != season {
            continue;
        }
        let expected = width as usize * height as usize * 4;
        while !runs.0.is_empty() {
            let count = runs.u32()? as usize;
            let pixel = runs.take(4)?;
            if count > (expected - ground.len()) / 4 {
                return Err("invalid ground run".into());
            }
            for _ in 0..count {
                ground.extend_from_slice(pixel);
            }
        }
        if ground.len() != expected {
            return Err("invalid ground size".into());
        }
    }
    let expected = width as usize * height as usize;
    let length = reader.u32()? as usize;
    let mut runs = Reader(reader.take(length)?);
    let mut surface = Vec::with_capacity(expected);
    while !runs.0.is_empty() {
        let count = runs.u32()? as usize;
        let value = runs.take(1)?[0];
        if count > expected - surface.len() || value as usize >= crate::Surface::COUNT {
            return Err("invalid surface run".into());
        }
        surface.resize(surface.len() + count, value);
    }
    if surface.len() != expected {
        return Err("invalid surface size".into());
    }
    let count = reader.u32()?;
    let mut meshes = Vec::new();
    for _ in 0..count {
        let spans = reader.u32()?;
        let mut buildings = Vec::new();
        for _ in 0..spans {
            buildings.push((reader.u32()?, reader.u32()?));
        }
        let count = reader.u32()? as usize;
        if buildings.iter().any(|&(a, b)| a >= b || b as usize > count) {
            return Err("invalid building span".into());
        }
        if indexed_roads && spans == 0 {
            if count > u16::MAX as usize + 1 || count > reader.0.len() / 12 {
                return Err("invalid road vertex count".into());
            }
            let mut positions = Vec::with_capacity(count);
            for _ in 0..count {
                positions.push([reader.f32()?, reader.f32()?, reader.f32()?]);
            }
            let index_count = reader.u32()? as usize;
            if index_count % 3 != 0 || index_count > reader.0.len() / 2 {
                return Err("invalid road index count".into());
            }
            let mut indices = Vec::with_capacity(index_count);
            for _ in 0..index_count {
                let index = u16::from_le_bytes(reader.take(2)?.try_into().unwrap());
                if index as usize >= count {
                    return Err("invalid road index".into());
                }
                indices.push(index);
            }
            meshes.push(BakedMesh {
                indices,
                buildings,
                positions,
                normals: vec![[0., 0., 1.]; count],
                palette: vec![56; count],
            });
            continue;
        }
        if count > reader.0.len() / 25 {
            return Err("truncated baked vertices".into());
        }
        let mut mesh = BakedMesh {
            indices: Vec::new(),
            buildings,
            positions: Vec::with_capacity(count),
            normals: Vec::with_capacity(count),
            palette: Vec::with_capacity(count),
        };
        for _ in 0..count {
            mesh.positions
                .push([reader.f32()?, reader.f32()?, reader.f32()?]);
            mesh.normals
                .push([reader.f32()?, reader.f32()?, reader.f32()?]);
            let index = reader.take(1)?[0];
            if index > WINDOW_PALETTE {
                return Err("invalid baked material".into());
            }
            mesh.palette.push(index);
        }
        meshes.push(mesh);
    }
    let count = reader.u32()?;
    let mut places = Vec::new();
    for _ in 0..count {
        let position = [reader.f32()?, reader.f32()?, reader.f32()?];
        let mut string = || {
            let length = reader.u32()? as usize;
            String::from_utf8(reader.take(length)?.to_vec()).map_err(|e| e.to_string())
        };
        let id = if has_fields { string()? } else { String::new() };
        places.push(BakedPlace {
            position,
            id,
            name: string()?,
            kind: string()?,
        });
    }
    let route_length = reader.u32()? as usize;
    let streets = serde_json::from_slice(reader.take(route_length)?)
        .map_err(|e| format!("invalid street routes: {e}"))?;
    let count = reader.u32()? as usize;
    if count % 3 != 0 || count > reader.0.len() / 24 {
        return Err("invalid water mesh".into());
    }
    let mut water = crate::water::WaterMesh::default();
    for _ in 0..count {
        water
            .positions
            .push([reader.f32()?, reader.f32()?, reader.f32()?]);
        water
            .normals
            .push([reader.f32()?, reader.f32()?, reader.f32()?]);
    }
    let water_mask = reader.take(160 * 160)?.to_vec();
    let mut trees = Vec::new();
    if has_trees {
        let count = reader.u32()? as usize;
        if count > reader.0.len() / 16 {
            return Err("invalid tree count".into());
        }
        trees.reserve(count);
        for _ in 0..count {
            let position = [reader.f32()?, reader.f32()?, reader.f32()?];
            if !position.iter().all(|value| value.is_finite()) {
                return Err("invalid tree position".into());
            }
            trees.push(crate::forest::Tree {
                position,
                variation: reader.u32()?,
            });
        }
    }
    let mut fields = None;
    if has_fields {
        let count = reader.u32()? as usize;
        if count > 0 {
            if count > reader.0.len() / 24 {
                return Err("invalid field count".into());
            }
            let mut table = Vec::with_capacity(count * 2);
            for _ in 0..count {
                let rect = [reader.f32()?, reader.f32()?, reader.f32()?, reader.f32()?];
                let flags = reader.u32()?;
                let period = reader.f32()?;
                table.push(rect);
                table.push([flags as f32, period, 0.0, 0.0]);
            }
            let texels = width as usize * height as usize;
            if reader.0.len() < texels * 4 {
                return Err("truncated field layer".into());
            }
            let mut ids = Vec::with_capacity(texels);
            for _ in 0..texels {
                let id = reader.u32()?;
                if id as usize > count {
                    return Err("invalid field id".into());
                }
                ids.push(id);
            }
            let lattice = [reader.u32()?, reader.u32()?];
            let step = reader.u32()?;
            let nodes = lattice[0] as usize * lattice[1] as usize;
            if lattice.iter().any(|n| *n < 2) || step == 0 || reader.0.len() < nodes * 8 {
                return Err("invalid field lattice".into());
            }
            let mut uv = Vec::with_capacity(nodes);
            for _ in 0..nodes {
                uv.push([reader.f32()?, reader.f32()?]);
            }
            fields = Some(BakedFields { ids, lattice, step, uv, table });
        }
    }
    if !reader.0.is_empty() {
        return Err("trailing baked city bytes".into());
    }
    Ok(BakedCity {
        water,
        water_mask,
        streets,
        places,
        ground_mesh,
        trees,
        navigation_height,
        width,
        height,
        centre,
        size,
        ground,
        surface,
        meshes,
        fields,
    })
}

/// Linear vertex colors; only this inexpensive palette changes with the season.
pub fn building_palette(season: Season) -> Vec<[f32; 4]> {
    let linear = |v: u8| {
        let s = v as f32 / 255.;
        if s <= 0.04045 {
            s / 12.92
        } else {
            ((s + 0.055) / 1.055).powf(2.4)
        }
    };
    let mut colors = Vec::new();
    for style in Style::ALL {
        for tone in 0..4 {
            let rgb = cell_color(
                Cell::Roof {
                    style,
                    tone,
                    shade: Shade::Flat,
                    level: 0,
                },
                season,
            )
            .map(linear);
            colors.push([rgb[0], rgb[1], rgb[2], 1.]);
            colors.push([rgb[0] * 0.8, rgb[1] * 0.8, rgb[2] * 0.8, 1.]);
        }
    }
    let gray = linear(104);
    colors.push([gray, gray, gray, 1.0]);
    debug_assert_eq!(colors.len(), usize::from(crate::massing::WALL_PALETTE));
    for rgb in crate::massing::Wall::COLORS {
        let [r, g, b] = rgb.map(linear);
        colors.push([r, g, b, 1.0]);
    }
    // Window glass: dark by day; the view lights it at night.
    colors.push([linear(46), linear(56), linear(66), 1.0]);
    colors
}
fn write_u32(out: &mut Vec<u8>, value: u32) {
    out.extend_from_slice(&value.to_le_bytes());
}
fn write_f32(out: &mut Vec<u8>, value: f32) {
    out.extend_from_slice(&value.to_le_bytes());
}
struct Reader<'a>(&'a [u8]);
impl<'a> Reader<'a> {
    fn take(&mut self, length: usize) -> Result<&'a [u8], String> {
        if length > self.0.len() {
            return Err("truncated baked city".into());
        }
        let (head, tail) = self.0.split_at(length);
        self.0 = tail;
        Ok(head)
    }
    fn u32(&mut self) -> Result<u32, String> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn f32(&mut self) -> Result<f32, String> {
        Ok(f32::from_le_bytes(self.take(4)?.try_into().unwrap()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn procedural_bakes_place_every_node() {
        let json = r#"{
            "id": "tiny", "name": "Tiny",
            "nodes": [
                {"id": "square", "name": "Square", "type": "plaza", "pos": [0, 0]},
                {"id": "mill", "name": "Mill", "type": "shop", "pos": [120, 40]},
                {"id": "farm", "name": "Farm", "type": "home", "pos": [-90, 150]}
            ],
            "edges": [["square", "mill"], ["square", "farm"]]
        }"#;
        let map = Map::from(serde_json::from_str::<tmz_map::City>(json).unwrap());
        let moved = &map.nodes[0];
        let overrides = BTreeMap::from([(moved.id.clone(), [moved.pos[0] + 10.0, moved.pos[1]])]);
        let city = load_city(&bake_city_with_positions(&map, None, &overrides), Season::Summer).unwrap();
        assert_eq!(city.places.len(), map.nodes.len());
        for (place, node) in city.places.iter().zip(&map.nodes) {
            assert_eq!((&place.id, &place.name, &place.kind), (&node.id, &node.name, &node.kind));
            let x = overrides.get(&node.id).map_or(node.pos[0], |p| p[0]);
            assert_eq!(place.position, [x, -node.pos[1], 2.0]);
        }
    }

    #[test]
    #[ignore = "requires OVERWORLD_CITY_FIXTURES"]
    fn baked_assets_preserve_ground_geometry_and_seasons() {
        let map = crate::fixtures::map();
        let map = &map;
        let (terrain, massings, fields) = crate::generate_city(map, CITY_SEED);
        let bytes = bake_city(map);
        let mut previous_positions = None;
        for season in SEASONS {
            let city = load_city(&bytes, season).unwrap();
            assert_eq!(city.ground, crate::render::ground_of(&fields.under, season));
            assert_eq!(city.surface, crate::render::surface_of(&fields.under));
            let baked = city.fields.as_ref().expect("procedural cities bake their fields");
            assert_eq!(baked.ids, fields.ids);
            assert_eq!(baked.table.len(), fields.fields.len() * 2);
            assert_eq!(baked.uv, fields.lattice.3);
            assert_eq!(baked.lattice, [fields.lattice.0 as u32, fields.lattice.1 as u32]);
            assert_eq!(city.size, terrain.size());
            assert_eq!(city.centre, terrain.centre());
            assert_eq!(load_city_bounds(&bytes).unwrap(), (city.centre, city.size));
            assert!(!city.meshes.is_empty());
            assert_eq!(
                city.meshes
                    .iter()
                    .map(|mesh| mesh.buildings.len())
                    .sum::<usize>(),
                massings.len()
            );
            let positions: Vec<_> = city
                .meshes
                .iter()
                .flat_map(|mesh| mesh.positions.iter().copied())
                .collect();
            if let Some(previous) = &previous_positions {
                assert_eq!(&positions, previous);
            }
            previous_positions = Some(positions);
            for mesh in &city.meshes {
                assert_eq!(mesh.positions.len(), mesh.normals.len());
                assert_eq!(mesh.positions.len(), mesh.palette.len());
                let triangles: Vec<usize> = if mesh.indices.is_empty() {
                    (0..mesh.positions.len()).collect()
                } else {
                    assert!(mesh.buildings.is_empty());
                    mesh.indices.iter().map(|&i| i as usize).collect()
                };
                assert_eq!(triangles.len() % 3, 0);
                if mesh.indices.is_empty() {
                    assert!(mesh.buildings.len() <= GEOMETRY_BATCH_LIMIT);
                    let mut tiles = mesh.buildings.iter().map(|&(start, end)| {
                        geometry_tile(
                            mesh.positions[start as usize..end as usize]
                                .iter()
                                .map(|&[x, y, _]| [x, -y]),
                        )
                    });
                    let first = tiles.next().expect("building batch");
                    assert!(tiles.all(|tile| tile == first));
                    let mut end = 0;
                    for &(a, b) in &mesh.buildings {
                        assert_eq!(a, end, "building ranges must partition complete batches");
                        assert_eq!(a % 3, 0);
                        assert_eq!(b % 3, 0);
                        end = b;
                    }
                    assert_eq!(end as usize, mesh.positions.len());
                } else {
                    assert!(mesh.buildings.is_empty(), "roads must never fade");
                }
                for triangle in triangles.chunks_exact(3) {
                    let [a, b, c] =
                        [triangle[0], triangle[1], triangle[2]].map(|i| mesh.positions[i]);
                    let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
                    let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
                    let cross = [
                        u[1] * v[2] - u[2] * v[1],
                        u[2] * v[0] - u[0] * v[2],
                        u[0] * v[1] - u[1] * v[0],
                    ];
                    assert!(
                        cross
                            .into_iter()
                            .zip(mesh.normals[triangle[0]])
                            .map(|(a, b)| a * b)
                            .sum::<f32>()
                            > 0.0,
                        "winding must match outward normal"
                    );
                }
            }
        }
        assert_ne!(
            building_palette(Season::Summer),
            building_palette(Season::Winter)
        );
        for length in [0, 7, bytes.len() / 2, bytes.len() - 1] {
            assert!(load_city(&bytes[..length], Season::Summer).is_err());
        }
        let mut renamed = map.clone();
        renamed.nodes[0].name = "Only a display name".into();
        assert_eq!(map_fingerprint(map), map_fingerprint(&renamed));
        let mut changed = map.clone();
        changed.nodes[0].pos[0] += 1.0;
        assert_ne!(map_fingerprint(map), map_fingerprint(&changed));
    }
}
