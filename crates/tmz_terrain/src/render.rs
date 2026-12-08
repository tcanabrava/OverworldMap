//! Turning cells into pixels, with a palette per season.

use crate::cell::{Cell, Shade, Style};
use crate::generate::Terrain;
use crate::theme::Theme;
use crate::noise::hash;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Season {
    Summer,
    Autumn,
    Winter,
    Spring,
}

impl Season {
    /// From a season id in `seasons.json` (unknown ids look like summer).
    pub fn from_id(id: &str) -> Self {
        match id {
            "autumn" => Season::Autumn,
            "winter" => Season::Winter,
            "spring" => Season::Spring,
            _ => Season::Summer,
        }
    }
}

type Rgb = [u8; 3];

fn scale(c: Rgb, f: f32) -> Rgb {
    c.map(|v| (v as f32 * f).round().clamp(0.0, 255.0) as u8)
}

fn pick(options: &[Rgb], i: u8) -> Rgb {
    options[i as usize % options.len()]
}

fn roof_color(theme: &Theme, style: Style, tone: u8, season: Season) -> Rgb {
    let spec = theme.spec(style);
    let tones = if season == Season::Winter && spec.snow { &theme.land.snow_roofs } else { &spec.roof_colors };
    tones[tone as usize % tones.len()].0
}

fn tree_color(v: u8, season: Season) -> Rgb {
    match season {
        Season::Summer => pick(
            &[[28, 70, 34], [42, 96, 46], [50, 110, 52], [78, 140, 66]],
            v,
        ),
        Season::Autumn => pick(
            &[[86, 44, 22], [180, 92, 34], [152, 62, 30], [214, 150, 52]],
            v,
        ),
        Season::Winter => pick(
            &[[38, 54, 48], [52, 72, 62], [60, 80, 70], [232, 236, 242]],
            v,
        ),
        Season::Spring => pick(
            &[[46, 96, 46], [72, 140, 64], [88, 160, 74], [238, 172, 204]],
            v,
        ),
    }
}

fn grass(season: Season, v: u8) -> Rgb {
    match season {
        Season::Summer => pick(&[[96, 150, 72], [104, 158, 78], [90, 142, 68]], v),
        Season::Autumn => pick(&[[132, 140, 74], [140, 134, 70], [124, 130, 72]], v),
        Season::Winter => pick(&[[226, 230, 236], [218, 224, 232], [232, 236, 240]], v),
        Season::Spring => pick(&[[108, 176, 84], [118, 186, 90], [100, 168, 80]], v),
    }
}

/// A cell's colour in the built-in theme. See [`Theme::cell_color`].
pub fn cell_color(cell: Cell, season: Season) -> Rgb {
    crate::theme::builtin().cell_color(cell, season)
}

impl Theme {
    /// A cell's sRGB colour in `season`: the theme's ground colours where it
    /// has them, the built-in ones otherwise.
    pub fn cell_color(&self, cell: Cell, season: Season) -> Rgb {
        let rgb = self.ground_color(cell, season).unwrap_or_else(|| raw_color(self, cell, season));
        // Increase chroma in sRGB; keep neutral roads and seasonal snow neutral.
        let luminance = rgb[0] as f32 * 0.2126 + rgb[1] as f32 * 0.7152 + rgb[2] as f32 * 0.0722;
        rgb.map(|v| ((luminance + (v as f32 - luminance) * 1.35) * 1.03).clamp(0., 255.) as u8)
    }

    fn ground_color(&self, cell: Cell, season: Season) -> Option<Rgb> {
        let (kinds, variant): (&[&str], u8) = match cell {
            Cell::Grass(v) => (&["grass"], v),
            Cell::Meadow(v) => (&["meadow", "grass"], v),
            Cell::Forest(v) => (&["forest"], v),
            Cell::Park(9) => (&["lawn", "grass"], 1),
            Cell::Park(v) => (&["park", "forest"], v),
            Cell::Hedge => (&["hedge"], 0),
            Cell::Track => (&["track"], 0),
            Cell::Field { crop, .. } => (&["field"], crop),
            Cell::Water(_) => (&["water"], 0),
            Cell::Bank => (&["bank"], 0),
            Cell::Street => (&["street"], 0),
            Cell::Avenue => (&["avenue"], 0),
            Cell::Tram => (&["tram"], 0),
            Cell::Rail { tie } => (&["rail"], u8::from(tie)),
            Cell::Bridge => (&["bridge"], 0),
            Cell::Plaza => (&["plaza"], 0),
            Cell::Yard => (&["yard"], 0),
            Cell::Roof { .. } => return None,
        };
        let colors = kinds.iter().find_map(|kind| self.ground(kind, season))?;
        let base = colors[variant as usize % colors.len()].0;
        Some(match cell {
            Cell::Field { stripe: true, .. } => scale(base, 0.9),
            Cell::Water(v) => scale(base, 1.0 + v as f32 * 0.05),
            _ => base,
        })
    }
}

fn raw_color(theme: &Theme, cell: Cell, season: Season) -> Rgb {
    let winter = season == Season::Winter;
    let rgb = match cell {
        Cell::Grass(v) | Cell::Meadow(v) => grass(season, v),
        Cell::Forest(v) => tree_color(v, season),
        Cell::Park(9) => scale(grass(season, 1), if winter { 1.0 } else { 1.08 }),
        Cell::Park(v) => tree_color(v, season),
        Cell::Hedge => {
            if winter {
                [190, 198, 204]
            } else {
                scale(tree_color(1, season), 0.9)
            }
        }
        Cell::Field { crop, stripe } => {
            let base = match season {
                Season::Summer => pick(
                    &[
                        [214, 188, 92],
                        [148, 174, 80],
                        [190, 160, 96],
                        [222, 206, 120],
                    ],
                    crop,
                ),
                Season::Autumn => pick(
                    &[
                        [142, 100, 62],
                        [166, 128, 82],
                        [120, 90, 60],
                        [176, 148, 96],
                    ],
                    crop,
                ),
                Season::Winter => pick(&[[236, 238, 242], [226, 230, 236]], crop),
                Season::Spring => pick(
                    &[
                        [122, 182, 82],
                        [168, 200, 92],
                        [140, 170, 76],
                        [196, 206, 110],
                    ],
                    crop,
                ),
            };
            if stripe { scale(base, 0.9) } else { base }
        }
        Cell::Water(v) => {
            let base = if winter {
                [74, 98, 128]
            } else {
                [56, 108, 164]
            };
            scale(base, 1.0 + v as f32 * 0.05)
        }
        Cell::Bank => {
            if winter {
                [200, 206, 214]
            } else {
                scale(grass(season, 0), 0.8)
            }
        }
        Cell::Track => {
            if winter {
                [212, 212, 216]
            } else {
                [166, 142, 104]
            }
        }
        Cell::Street => [104, 104, 108],
        Cell::Avenue => [128, 128, 130],
        Cell::Tram => [150, 72, 70],
        Cell::Rail { tie } => {
            if tie {
                [60, 52, 48]
            } else {
                [92, 84, 80]
            }
        }
        Cell::Bridge => [158, 146, 128],
        Cell::Plaza => {
            if winter {
                [214, 216, 222]
            } else {
                [192, 184, 166]
            }
        }
        Cell::Yard => {
            if winter {
                [206, 210, 218]
            } else {
                [150, 144, 134]
            }
        }
        Cell::Roof { style, shade, tone, .. } => {
            let c = roof_color(theme, style, tone, season);
            match shade {
                Shade::Flat => c,
                Shade::Light => scale(c, 1.14),
                Shade::Dark => scale(c, 0.66),
            }
        }
    };
    rgb
}

/// What the ground is made of, for detail shading (noise, bumps). Season
/// independent; [`Terrain::render_surface`] gives one byte per texel.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
#[repr(u8)]
pub enum Surface {
    /// Lawns, meadows, verges.
    Grass = 0,
    /// Forests, park trees, hedges.
    Trees = 1,
    /// Crop fields.
    Field = 2,
    /// Yards and plazas, and what lies under roads and buildings.
    Paved = 3,
    /// River banks and the bed under water.
    Soil = 4,
}

impl Surface {
    pub const COUNT: usize = 5;

    pub fn of(cell: Cell) -> Self {
        match cell {
            Cell::Grass(_) | Cell::Meadow(_) | Cell::Park(9) => Surface::Grass,
            Cell::Forest(_) | Cell::Park(_) | Cell::Hedge => Surface::Trees,
            Cell::Field { .. } => Surface::Field,
            Cell::Water(_) | Cell::Bank | Cell::Bridge | Cell::Track => Surface::Soil,
            Cell::Plaza
            | Cell::Yard
            | Cell::Roof { .. }
            | Cell::Street
            | Cell::Avenue
            | Cell::Tram
            | Cell::Rail { .. } => Surface::Paved,
        }
    }
}

impl Terrain {
    /// One [`Surface`] byte per texel, matching [`Terrain::render_ground`].
    pub fn render_surface(&self) -> Vec<u8> {
        surface_of(&self.cells)
    }

    /// Ground beneath vector buildings and roads. Raster roofs and streets
    /// become neutral yards; water pixels become banks beneath the vector water surface.
    pub fn render_ground(&self, season: Season) -> Vec<u8> {
        ground_of(&self.cells, &self.theme, season)
    }
}

/// [`Terrain::render_surface`] for any cells.
pub(crate) fn surface_of(cells: &[Cell]) -> Vec<u8> {
    cells.iter().map(|cell| Surface::of(*cell) as u8).collect()
}

/// [`Terrain::render_ground`] for any cells.
pub(crate) fn ground_of(cells: &[Cell], theme: &Theme, season: Season) -> Vec<u8> {
    let mut out = Vec::with_capacity(cells.len() * 4);
    for cell in cells {
        let ground = if matches!(cell, Cell::Bridge | Cell::Water(_)) {
            Cell::Bank
        } else if cell.is_roof() || cell.is_road() {
            Cell::Yard
        } else {
            *cell
        };
        out.extend_from_slice(&theme.cell_color(ground, season));
        out.push(255);
    }
    out
}

impl Terrain {
    /// RGBA8 pixels (row-major, top-left first) for `season`.
    pub fn render(&self, season: Season) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.cells.len() * 4);
        for (i, cell) in self.cells.iter().enumerate() {
            let c = self.theme.cell_color(*cell, season);
            // A little per-texel grain so flat areas don't look plastic.
            let grain = (hash(0xC0FFEE, i as i64, 0) % 13) as i16 - 6;
            for v in c {
                out.push((v as i16 + grain).clamp(0, 255) as u8);
            }
            out.push(255);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn winter_is_whiter_than_summer() {
        let g = |s| {
            cell_color(Cell::Grass(0), s)
                .iter()
                .map(|v| *v as u32)
                .sum::<u32>()
        };
        assert!(g(Season::Winter) > g(Season::Summer) + 200);
    }
}
