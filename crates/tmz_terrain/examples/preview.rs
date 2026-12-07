//! Writes the terrain of the first map as PPM images, one per season.
//!
//!     cargo run --release -p tmz_terrain --example preview -- CITY_JSON OUT_DIR

use tmz_map::{City, Map};
use tmz_terrain::{Season, generate};
use std::io::Write;

fn main() {
    let path = std::env::args().nth(1).expect("CITY_JSON argument");
    let out = std::env::args().nth(2).unwrap_or_else(|| ".".into());
    let city: City = serde_json::from_slice(&std::fs::read(path).expect("city file")).expect("city JSON");
    let start = std::time::Instant::now();
    let terrain = generate(&Map::from(city), 1);
    println!("generated {}x{} texels in {:?}", terrain.width, terrain.height, start.elapsed());
    for (name, season) in [("summer", Season::Summer), ("autumn", Season::Autumn), ("winter", Season::Winter), ("spring", Season::Spring)] {
        let start = std::time::Instant::now();
        let rgba = terrain.render(season);
        let path = format!("{out}/terrain_{name}.ppm");
        let mut f = std::fs::File::create(&path).expect("create file");
        write!(f, "P6\n{} {}\n255\n", terrain.width, terrain.height).unwrap();
        let rgb: Vec<u8> = rgba.chunks(4).flat_map(|p| [p[0], p[1], p[2]]).collect();
        f.write_all(&rgb).unwrap();
        println!("{path} in {:?}", start.elapsed());
    }
}
