//! Themes, architects and landmarks through the public API, as a game uses
//! them.

use std::sync::Arc;
use tmz_map::{City, Map};
use tmz_terrain::architect::{Architect, Builder, BuildingLot, Paint};
use tmz_terrain::baked::{BakeOptions, bake, load_city};
use tmz_terrain::theme::{Rgb, Theme};
use tmz_terrain::{Cell, Season, generate_themed};

const CITY: &str = r#"{
    "id": "test", "name": "Test",
    "districts": [{ "id": "core", "name": "Core", "pos": [0, 0], "style": "spire" }],
    "nodes": [
        {"id": "a", "name": "A", "type": "plaza", "pos": [0, 0], "district": "core"},
        {"id": "b", "name": "B", "type": "shop", "pos": [80, 30], "district": "core"},
        {"id": "c", "name": "C", "type": "home", "pos": [-60, 70], "district": "core"},
        {"id": "keep", "name": "Keep", "type": "castle", "pos": [40, -90], "district": "core",
         "landmark": { "radius": 30, "height": 260 }}
    ],
    "edges": [["a", "b"], ["a", "c"], ["a", "keep"]]
}"#;

const MARS: &str = r##"{
    "default_style": "spire",
    "styles": [{
        "id": "spire", "layout": "perimeter", "block": [11, 10], "height": [10, 6],
        "roofs": [{ "kind": "flat", "parapet": 0.5 }],
        "roof_colors": ["#d0c8c0"], "snow": false,
        "walls": ["#e0dcd4"], "windows": { "kind": "bands" },
        "architect": "crystal"
    }],
    "land": {
        "farmland": false, "trees": false,
        "ground": { "grass": ["#b4643c", "#a85a36"] },
        "water": ["#203040", "#304050"]
    }
}"##;

const GLOW: Rgb = Rgb::new(150, 220, 255);

/// A crystal spire on every lot.
struct Crystals;

impl Architect for Crystals {
    fn build(&self, lot: &BuildingLot, out: &mut Builder) {
        let [x, y] = lot.centre;
        let base = lot.corners(0.5).map(|[x, y]| [x, y, lot.base]);
        let tip = [x, y, lot.base + lot.eave * 2.0];
        for i in 0..4 {
            out.face(&[base[i], base[(i + 1) % 4], tip], Paint::Color(GLOW));
        }
    }
}

fn map() -> Map {
    Map::from(serde_json::from_str::<City>(CITY).unwrap())
}

fn mars() -> Arc<Theme> {
    Arc::new(Theme::from_json(MARS).unwrap().with_architect("crystal", Crystals))
}

#[test]
fn a_theme_changes_the_land() {
    let terrain = generate_themed(&map(), 1867, &mars());
    let count = |f: &dyn Fn(Cell) -> bool| terrain.cells.iter().filter(|c| f(**c)).count();
    assert!(count(&|c| c.is_roof()) > 0, "the spire style builds");
    assert_eq!(count(&|c| matches!(c, Cell::Field { .. } | Cell::Hedge | Cell::Track)), 0, "no farmland");
    assert_eq!(count(&|c| matches!(c, Cell::Forest(_))), 0, "no trees");
    let ground = terrain.theme.cell_color(Cell::Grass(0), Season::Summer);
    assert!(ground[0] > ground[1] && ground[0] > ground[2], "red dust, got {ground:?}");
}

#[test]
fn architects_build_and_the_bake_carries_their_colours() {
    let bytes = bake(&map(), &BakeOptions { theme: Some(mars()), ..Default::default() });
    let city = load_city(&bytes, Season::Summer).unwrap();
    assert!(city.trees.is_empty());
    let glow = GLOW.linear();
    let vertices: Vec<_> = city
        .meshes
        .iter()
        .filter(|m| m.indices.is_empty())
        .flat_map(|m| m.palette.iter().map(|&i| city.palette[i as usize]))
        .collect();
    assert!(!vertices.is_empty());
    assert!(vertices.iter().all(|c| *c == glow), "every building is a crystal");
    assert_eq!(city.colors.water[0], Rgb::new(0x20, 0x30, 0x40).linear());
}

#[test]
fn landmarks_stay_clear_and_under_the_navigation_plane() {
    let map = map();
    let terrain = generate_themed(&map, 1867, &Arc::new(Theme::default()));
    let keep = map.node("keep").unwrap().pos;
    let at = |p: [f32; 2]| {
        let x = ((p[0] - terrain.origin[0]) / terrain.texel) as usize;
        let y = ((p[1] - terrain.origin[1]) / terrain.texel) as usize;
        terrain.cell(x, y)
    };
    for (dx, dy) in [(0.0, 20.0), (20.0, 0.0), (-15.0, -15.0)] {
        let cell = at([keep[0] + dx, keep[1] + dy]);
        assert!(cell == Cell::Plaza || cell.is_road(), "{cell:?} inside the landmark");
    }
    let city = load_city(&bake(&map, &BakeOptions::default()), Season::Summer).unwrap();
    assert!(city.navigation_height >= 272.0, "{}", city.navigation_height);
    assert!(city.places.iter().any(|p| p.id == "keep"));
}

#[test]
fn invalid_themes_are_reported() {
    let theme = Theme::from_json(MARS).unwrap();
    assert!(theme.validate().unwrap_err().contains("crystal"), "architect not registered");
    assert!(Theme::from_json(r#"{ "styles": [{ "id": "x", "roof_colors": ["red"] }] }"#).is_err());
}
