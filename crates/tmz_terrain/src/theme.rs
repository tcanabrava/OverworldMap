//! Themes: what a city is built of and what its land looks like.
//!
//! A [`Theme`] lists building styles ([`StyleSpec`]) that districts pick by
//! id, and describes the land around them ([`Land`]): ground colours,
//! farmland, trees, water. [`Theme::default`] is the built-in European
//! theme. Themes are plain data, so they load from JSON:
//!
//! ```json
//! {
//!   "default_style": "dome",
//!   "styles": [
//!     { "id": "dome", "layout": "detached", "height": [4, 3],
//!       "roofs": [{ "kind": "flat", "parapet": 0.6 }],
//!       "roof_colors": ["#d8d4cc", "#c8c2b8"], "snow": false,
//!       "walls": ["#e8e4dc"], "windows": { "kind": "bands" } }
//!   ],
//!   "land": { "farmland": false, "trees": false,
//!             "ground": { "grass": ["#b4643c", "#a85a36", "#bc6e44"] } }
//! }
//! ```
//!
//! Shapes that boxes and roofs can't make (crystals, domes) come from an
//! [`Architect`] registered on the theme.

use crate::architect::Architect;
use crate::cell::Style;
use crate::render::Season;
use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::collections::BTreeMap;
use std::sync::Arc;

/// An sRGB colour. In JSON, `"#rrggbb"` or `[r, g, b]`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Rgb(pub [u8; 3]);

impl Rgb {
    pub const fn new(r: u8, g: u8, b: u8) -> Self {
        Rgb([r, g, b])
    }

    /// Linear RGBA, for vertex colours.
    pub fn linear(self) -> [f32; 4] {
        let [r, g, b] = self.0.map(|v| {
            let s = v as f32 / 255.;
            if s <= 0.04045 { s / 12.92 } else { ((s + 0.055) / 1.055).powf(2.4) }
        });
        [r, g, b, 1.0]
    }
}

impl Serialize for Rgb {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        let [r, g, b] = self.0;
        s.serialize_str(&format!("#{r:02x}{g:02x}{b:02x}"))
    }
}

impl<'de> Deserialize<'de> for Rgb {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Repr {
            Hex(String),
            Array([u8; 3]),
        }
        match Repr::deserialize(d)? {
            Repr::Array(rgb) => Ok(Rgb(rgb)),
            Repr::Hex(hex) => {
                let digits = hex.strip_prefix('#').unwrap_or(&hex);
                let value = u32::from_str_radix(digits, 16)
                    .ok()
                    .filter(|_| digits.len() == 6)
                    .ok_or_else(|| serde::de::Error::custom(format!("colour {hex:?} is not #rrggbb")))?;
                Ok(Rgb([(value >> 16) as u8, (value >> 8) as u8, value as u8]))
            }
        }
    }
}

/// One value per season. In JSON, either one value for every season or
/// `{"summer": ..., "autumn": ..., "winter": ..., "spring": ...}`, where
/// missing seasons copy summer.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Seasonal<T> {
    pub summer: T,
    pub autumn: T,
    pub winter: T,
    pub spring: T,
}

impl<T: Clone> Seasonal<T> {
    /// The same value in every season.
    pub fn all(value: T) -> Self {
        Seasonal { summer: value.clone(), autumn: value.clone(), winter: value.clone(), spring: value }
    }

    pub fn get(&self, season: Season) -> &T {
        match season {
            Season::Summer => &self.summer,
            Season::Autumn => &self.autumn,
            Season::Winter => &self.winter,
            Season::Spring => &self.spring,
        }
    }

    pub fn map<U>(&self, f: impl Fn(&T) -> U) -> Seasonal<U> {
        Seasonal { summer: f(&self.summer), autumn: f(&self.autumn), winter: f(&self.winter), spring: f(&self.spring) }
    }
}

impl<T: Serialize> Serialize for Seasonal<T> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        use serde::ser::SerializeStruct;
        let mut out = s.serialize_struct("Seasonal", 4)?;
        out.serialize_field("summer", &self.summer)?;
        out.serialize_field("autumn", &self.autumn)?;
        out.serialize_field("winter", &self.winter)?;
        out.serialize_field("spring", &self.spring)?;
        out.end()
    }
}

impl<'de, T: Deserialize<'de> + Clone> Deserialize<'de> for Seasonal<T> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields)]
        struct Each<T> {
            summer: T,
            autumn: Option<T>,
            winter: Option<T>,
            spring: Option<T>,
        }
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Repr<T> {
            Each(Each<T>),
            All(T),
        }
        Ok(match Repr::<T>::deserialize(d)? {
            Repr::All(value) => Seasonal::all(value),
            Repr::Each(each) => Seasonal {
                autumn: each.autumn.unwrap_or_else(|| each.summer.clone()),
                winter: each.winter.unwrap_or_else(|| each.summer.clone()),
                spring: each.spring.unwrap_or_else(|| each.summer.clone()),
                summer: each.summer,
            },
        })
    }
}

/// How a style fills a city block.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Layout {
    /// Narrow houses side by side, sometimes around a courtyard.
    Terraced,
    /// One building along each side of the block, around a courtyard.
    Perimeter,
    /// One or two tall buildings on a plaza.
    Towers,
    /// A hall and a wing among lawns.
    Campus,
    /// Detached houses in gardens; every second cross street is left out.
    Detached,
    /// One broken building per block.
    Ruin,
}

/// Roof shapes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RoofKind {
    Flat,
    Gable,
    Hip,
}

/// One roof a style can have, chosen in proportion to `weight`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct RoofChoice {
    pub kind: RoofKind,
    pub weight: f32,
    /// Pitch range in degrees, for gabled and hipped roofs.
    pub pitch: [f32; 2],
    /// Parapet height in map units, for flat roofs.
    pub parapet: f32,
}

impl Default for RoofChoice {
    fn default() -> Self {
        RoofChoice { kind: RoofKind::Gable, weight: 1.0, pitch: [30.0, 40.0], parapet: 0.8 }
    }
}

impl RoofChoice {
    pub fn flat(weight: f32, parapet: f32) -> Self {
        RoofChoice { kind: RoofKind::Flat, weight, parapet, ..Default::default() }
    }

    pub fn pitched(kind: RoofKind, weight: f32, pitch: [f32; 2]) -> Self {
        RoofChoice { kind, weight, pitch, ..Default::default() }
    }
}

/// Window patterns.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum WindowKind {
    /// One window per bay and floor.
    Punched,
    /// A band of glass per floor.
    Bands,
    None,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Windows {
    pub kind: WindowKind,
    /// Bay width in map units.
    pub bay: f32,
    /// Wide shop windows on the ground floor of buildings with three or
    /// more floors.
    pub shops: bool,
    /// Share of bays left blank (0 to 1).
    pub blank: f32,
}

impl Default for Windows {
    fn default() -> Self {
        Windows { kind: WindowKind::Punched, bay: 3.0, shops: false, blank: 0.0 }
    }
}

/// A building style.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct StyleSpec {
    /// What districts write in their `style` field.
    pub id: String,
    pub layout: Layout,
    /// Block size in texels (3 map units each), street included.
    pub block: [u8; 2],
    /// How far the style's places reach, in map units: around ordinary
    /// places, and around `street` places.
    pub reach: [f32; 2],
    /// Wall height: base and random extra, in map units, at the district
    /// core. Buildings get lower towards the edge of town.
    pub height: [f32; 2],
    pub roofs: Vec<RoofChoice>,
    /// Roof colours, one per tone.
    pub roof_colors: Vec<Rgb>,
    /// Snow on the roofs in winter.
    pub snow: bool,
    /// Wall colours to choose from.
    pub walls: Vec<Rgb>,
    pub windows: Windows,
    /// Tall buildings stand on a wider podium and carry a plant room.
    pub podium: bool,
    /// Name of an [`Architect`] on the theme that builds this style's
    /// buildings instead of boxes and roofs.
    pub architect: Option<String>,
}

impl Default for StyleSpec {
    fn default() -> Self {
        StyleSpec {
            id: String::new(),
            layout: Layout::Detached,
            block: [10, 7],
            reach: [92.0, 72.0],
            height: [4.0, 5.0],
            roofs: vec![RoofChoice::default()],
            roof_colors: vec![Rgb::new(182, 92, 70)],
            snow: true,
            walls: vec![Rgb::new(232, 230, 222)],
            windows: Windows::default(),
            podium: false,
            architect: None,
        }
    }
}

/// Around places of type `kind`, `style` takes over within `radius`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Around {
    pub kind: String,
    pub style: String,
    pub radius: f32,
}

/// Farm buildings out in the fields.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Farmstead {
    /// Style of the farmhouse and shed.
    pub style: String,
    /// Barn wall colour.
    pub barn: Rgb,
}

impl Default for Farmstead {
    fn default() -> Self {
        Farmstead { style: "village".into(), barn: Rgb::new(118, 64, 50) }
    }
}

/// Tree colours for the 3D view.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct TreeColors {
    /// Four crown colours per season for broadleaf trees.
    pub foliage: Seasonal<Vec<Rgb>>,
    pub needles: Seasonal<Rgb>,
    pub bark: Rgb,
    pub snow: Rgb,
    /// Broadleaf trees lose their leaves in winter.
    pub bare_in_winter: bool,
}

impl Default for TreeColors {
    fn default() -> Self {
        let hex = |v: u32| Rgb::new((v >> 16) as u8, (v >> 8) as u8, v as u8);
        let four = |a: [u32; 4]| a.map(hex).to_vec();
        TreeColors {
            foliage: Seasonal {
                summer: four([0x437b3e, 0x528e44, 0x689b49, 0x386b41]),
                autumn: four([0xbd6430, 0xcf8c32, 0xa44734, 0xe0ac42]),
                winter: four([0x437b3e, 0x528e44, 0x689b49, 0x386b41]),
                spring: four([0x80b959, 0x9bc86a, 0xe8a9bd, 0x6ba257]),
            },
            needles: Seasonal {
                summer: hex(0x2c6746),
                autumn: hex(0x3e663e),
                winter: hex(0x2c5e4c),
                spring: hex(0x437c4c),
            },
            bark: hex(0x73513b),
            snow: hex(0xe3eff5),
            bare_in_winter: true,
        }
    }
}

/// The land around the buildings.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Land {
    /// Fields, hedges, tracks and farmsteads outside town. Without, the
    /// countryside is open `meadow` ground.
    pub farmland: bool,
    /// Farm buildings in some fields; `None` for none.
    pub farmstead: Option<Farmstead>,
    /// Forests, park trees and hedgerow trees. Without, they become
    /// `meadow` and `grass` ground.
    pub trees: bool,
    /// Ground colours by kind, replacing the built-in ones. Kinds: `grass`,
    /// `meadow`, `forest`, `field` (one colour per crop), `hedge`, `track`,
    /// `park`, `lawn`, `water`, `bank`, `street`, `avenue`, `tram`, `rail`,
    /// `bridge`, `plaza`, `yard`. Several colours are variations.
    pub ground: BTreeMap<String, Seasonal<Vec<Rgb>>>,
    /// Roof colours in winter, for styles with `snow`.
    pub snow_roofs: Vec<Rgb>,
    pub trees_colors: TreeColors,
    /// Water in the 3D view: deep and shallow.
    pub water: [Rgb; 2],
}

impl Default for Land {
    fn default() -> Self {
        Land {
            farmland: true,
            farmstead: Some(Farmstead::default()),
            trees: true,
            ground: BTreeMap::new(),
            snow_roofs: vec![Rgb::new(226, 230, 238), Rgb::new(214, 220, 230), Rgb::new(236, 238, 242)],
            trees_colors: TreeColors::default(),
            // sRGB of the view's former linear water colours.
            water: [Rgb::new(22, 97, 147), Rgb::new(36, 155, 182)],
        }
    }
}

/// What a city is built of. See the [module docs](self).
#[derive(Clone, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Theme {
    pub styles: Vec<StyleSpec>,
    /// Style of districts without a `style`, or with one the theme doesn't
    /// have.
    pub default_style: String,
    pub around: Vec<Around>,
    pub land: Land,
    /// Code that builds styles with an `architect`, by name. Not part of
    /// the JSON: register them with [`Theme::with_architect`].
    #[serde(skip)]
    pub architects: BTreeMap<String, Arc<dyn Architect>>,
}

impl std::fmt::Debug for Theme {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Theme")
            .field("styles", &self.styles)
            .field("default_style", &self.default_style)
            .field("around", &self.around)
            .field("land", &self.land)
            .field("architects", &self.architects.keys().collect::<Vec<_>>())
            .finish()
    }
}

impl Default for Theme {
    /// The built-in theme: a European town with an old centre, city
    /// blocks, towers, suburbs and villages among fields and woods.
    fn default() -> Self {
        use Layout::*;
        use RoofKind::*;
        let rgb = |c: [u8; 3]| Rgb(c);
        let list = |cs: &[[u8; 3]]| cs.iter().copied().map(Rgb).collect::<Vec<_>>();
        let cream = [226, 214, 188];
        let white = [232, 230, 222];
        let ochre = [214, 178, 118];
        let rose = [212, 168, 150];
        let brick = [158, 84, 62];
        let sandstone = [196, 176, 140];
        let concrete = [150, 150, 146];
        let glass = [96, 122, 140];
        let houses = vec![RoofChoice::pitched(Gable, 0.6, [32.0, 42.0]), RoofChoice::pitched(Hip, 0.4, [28.0, 38.0])];
        let house_windows = Windows { bay: 3.2, blank: 0.3, ..Windows::default() };
        let styles = vec![
            StyleSpec {
                id: "old_town".into(),
                layout: Terraced,
                block: [7, 7],
                height: [9.0, 12.0],
                roofs: vec![RoofChoice::pitched(Gable, 0.75, [45.0, 55.0]), RoofChoice::pitched(Hip, 0.25, [40.0, 50.0])],
                roof_colors: list(&[[88, 94, 110], [104, 100, 112], [166, 92, 66], [96, 104, 118]]),
                walls: list(&[cream, ochre, rose, white, cream, sandstone]),
                windows: Windows { bay: 2.6, shops: true, ..Windows::default() },
                ..StyleSpec::default()
            },
            StyleSpec {
                id: "urban".into(),
                layout: Perimeter,
                block: [11, 10],
                height: [12.0, 18.0],
                roofs: vec![RoofChoice::flat(0.3, 0.8), RoofChoice::pitched(Hip, 0.7, [30.0, 40.0])],
                roof_colors: list(&[[176, 152, 132], [150, 142, 138], [186, 124, 92], [132, 128, 134]]),
                walls: list(&[sandstone, cream, white, brick, concrete, ochre]),
                windows: Windows { shops: true, ..Windows::default() },
                ..StyleSpec::default()
            },
            StyleSpec {
                id: "towers".into(),
                layout: Towers,
                block: [15, 13],
                height: [30.0, 90.0],
                roofs: vec![RoofChoice::flat(1.0, 1.2)],
                roof_colors: list(&[[112, 152, 192], [88, 126, 166], [150, 172, 194], [70, 104, 140]]),
                snow: false,
                walls: list(&[glass, glass, concrete]),
                windows: Windows { kind: WindowKind::Bands, ..Windows::default() },
                podium: true,
                ..StyleSpec::default()
            },
            StyleSpec {
                id: "suburb".into(),
                layout: Detached,
                block: [10, 7],
                roofs: houses.clone(),
                roof_colors: list(&[[182, 92, 70], [160, 82, 64], [122, 112, 106], [196, 112, 80]]),
                walls: list(&[white, cream, brick, sandstone]),
                windows: house_windows.clone(),
                ..StyleSpec::default()
            },
            StyleSpec {
                id: "village".into(),
                layout: Detached,
                block: [10, 7],
                reach: [55.0, 55.0],
                roofs: houses,
                roof_colors: list(&[[182, 92, 70], [160, 82, 64], [122, 112, 106], [196, 112, 80]]),
                walls: list(&[cream, white, sandstone, brick]),
                windows: house_windows,
                ..StyleSpec::default()
            },
            StyleSpec {
                id: "campus".into(),
                layout: Campus,
                block: [15, 13],
                height: [9.0, 9.0],
                roofs: vec![RoofChoice::flat(0.5, 0.8), RoofChoice::pitched(Hip, 0.5, [18.0, 25.0])],
                roof_colors: list(&[[204, 198, 186], [178, 172, 166]]),
                walls: list(&[brick, concrete, sandstone]),
                ..StyleSpec::default()
            },
            StyleSpec {
                id: "ruin".into(),
                layout: Ruin,
                block: [7, 7],
                height: [3.0, 6.0],
                roofs: vec![RoofChoice::flat(1.0, 0.0)],
                roof_colors: list(&[[104, 94, 86], [84, 78, 74], [96, 82, 70]]),
                walls: vec![rgb(concrete)],
                ..StyleSpec::default()
            },
        ];
        Theme {
            styles,
            default_style: "urban".into(),
            around: vec![
                Around { kind: "university".into(), style: "campus".into(), radius: 75.0 },
                Around { kind: "abandoned".into(), style: "ruin".into(), radius: 30.0 },
            ],
            land: Land::default(),
            architects: BTreeMap::new(),
        }
    }
}

impl Theme {
    /// A theme from JSON. Fields left out keep the built-in values; a theme
    /// that lists `styles` replaces all the built-in styles. Built-in
    /// `around` rules and the built-in farmstead are dropped when they name
    /// styles the theme doesn't have, unless the JSON sets them itself.
    pub fn from_json(json: &str) -> Result<Self, serde_json::Error> {
        let value: serde_json::Value = serde_json::from_str(json)?;
        let mut theme: Theme = serde_json::from_value(value.clone())?;
        let has = |path: &[&str]| {
            let mut v = &value;
            path.iter().all(|key| match v.get(key) {
                Some(next) => {
                    v = next;
                    true
                }
                None => false,
            })
        };
        if !has(&["around"]) {
            let styles: Vec<String> = theme.styles.iter().map(|s| s.id.clone()).collect();
            theme.around.retain(|a| styles.contains(&a.style));
        }
        if !has(&["land", "farmstead"])
            && let Some(farm) = &theme.land.farmstead
            && theme.style_named(&farm.style).is_none()
        {
            theme.land.farmstead = None;
        }
        Ok(theme)
    }

    /// Registers code that builds the styles whose `architect` is `name`.
    pub fn with_architect(mut self, name: impl Into<String>, architect: impl Architect + 'static) -> Self {
        self.architects.insert(name.into(), Arc::new(architect));
        self
    }

    /// The style a district's `style` field names, or the default style.
    pub fn style(&self, id: Option<&str>) -> Style {
        let find = |id: &str| self.styles.iter().position(|s| s.id == id);
        let index = id
            .and_then(find)
            .or_else(|| find(&self.default_style))
            .unwrap_or(0);
        Style(index as u8)
    }

    /// The style with this id, if the theme has it.
    pub fn style_named(&self, id: &str) -> Option<Style> {
        self.styles.iter().position(|s| s.id == id).map(|i| Style(i as u8))
    }

    pub fn spec(&self, style: Style) -> &StyleSpec {
        &self.styles[(style.0 as usize).min(self.styles.len() - 1)]
    }

    /// Checks that the theme can be used: at least one style, at most 255,
    /// colours in every list, styles and architects that exist.
    pub fn validate(&self) -> Result<(), String> {
        if self.styles.is_empty() || self.styles.len() > 255 {
            return Err("a theme needs between 1 and 255 styles".into());
        }
        for spec in &self.styles {
            let name = &spec.id;
            if spec.roof_colors.is_empty() || spec.walls.is_empty() || spec.roofs.is_empty() {
                return Err(format!("style {name:?} needs roof colours, walls and roofs"));
            }
            if spec.block.iter().any(|b| *b < 6) {
                return Err(format!("style {name:?}: blocks are at least 6 texels"));
            }
            if let Some(architect) = &spec.architect
                && !self.architects.contains_key(architect)
            {
                return Err(format!("style {name:?} uses architect {architect:?}, which is not registered"));
            }
        }
        for around in &self.around {
            if self.style_named(&around.style).is_none() {
                return Err(format!("`around` names unknown style {:?}", around.style));
            }
        }
        if let Some(farm) = &self.land.farmstead
            && self.style_named(&farm.style).is_none()
        {
            return Err(format!("farmstead style {:?} is not in the theme", farm.style));
        }
        if self.land.snow_roofs.is_empty() {
            return Err("snow_roofs needs at least one colour".into());
        }
        Ok(())
    }

    /// A hash of everything in the theme that shapes a bake (architects by
    /// name only), to combine with [`crate::baked::map_fingerprint`].
    pub fn fingerprint(&self) -> u64 {
        let json = serde_json::to_string(self).expect("themes serialize");
        let names: Vec<_> = self.architects.keys().collect();
        format!("{json}{names:?}").bytes().fold(0xcbf29ce484222325, |hash, byte| {
            (hash ^ byte as u64).wrapping_mul(0x100000001b3)
        })
    }

    /// Colours for ground kind `kind`, if the theme replaces them.
    pub(crate) fn ground(&self, kind: &str, season: Season) -> Option<&[Rgb]> {
        self.land.ground.get(kind).map(|colors| colors.get(season).as_slice()).filter(|c| !c.is_empty())
    }
}

/// The built-in theme, shared.
pub(crate) fn builtin() -> &'static Arc<Theme> {
    static THEME: std::sync::OnceLock<Arc<Theme>> = std::sync::OnceLock::new();
    THEME.get_or_init(|| Arc::new(Theme::default()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn json_round_trip_and_shorthands() {
        let theme = Theme::default();
        let json = serde_json::to_string(&theme).unwrap();
        let back = Theme::from_json(&json).unwrap();
        assert_eq!(serde_json::to_string(&back).unwrap(), json);
        assert_eq!(back.fingerprint(), theme.fingerprint());

        let custom = Theme::from_json(
            r##"{ "default_style": "dome",
                  "styles": [{ "id": "dome", "roof_colors": ["#102030", [1, 2, 3]] }],
                  "land": { "farmland": false,
                            "ground": { "grass": { "summer": ["#b4643c"], "winter": ["#ffffff"] } } } }"##,
        )
        .unwrap();
        custom.validate().unwrap();
        assert_eq!(custom.spec(custom.style(Some("nope"))).id, "dome");
        assert_eq!(custom.styles[0].roof_colors, vec![Rgb::new(16, 32, 48), Rgb::new(1, 2, 3)]);
        assert_eq!(custom.ground("grass", Season::Autumn), Some(&[Rgb::new(180, 100, 60)][..]));
        assert_eq!(custom.ground("grass", Season::Winter), Some(&[Rgb::new(255, 255, 255)][..]));
        assert!(Theme::from_json(r#"{ "styles": [{ "id": "x", "colour": 1 }] }"#).is_err());
    }

    #[test]
    fn validation_catches_missing_pieces() {
        Theme::default().validate().unwrap();
        let mut theme = Theme::default();
        theme.styles[0].architect = Some("crystal".into());
        assert!(theme.validate().unwrap_err().contains("crystal"));
        let mut theme = Theme::default();
        theme.land.farmstead = Some(Farmstead { style: "barn_style".into(), ..Default::default() });
        assert!(theme.validate().is_err());
    }
}
