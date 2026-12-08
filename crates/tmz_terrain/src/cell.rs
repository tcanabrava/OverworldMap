//! What one texel of terrain is.

/// A building style: an index into the [`Theme`](crate::theme::Theme)'s
/// styles. The constants name the built-in theme's styles.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Style(pub u8);

impl Style {
    /// Built-in theme: dense old houses with slate and tile roofs.
    pub const OLD_TOWN: Style = Style(0);
    /// Built-in theme: perimeter city blocks.
    pub const URBAN: Style = Style(1);
    /// Built-in theme: glass towers.
    pub const TOWERS: Style = Style(2);
    /// Built-in theme: detached houses with gardens.
    pub const SUBURB: Style = Style(3);
    /// Built-in theme: small villages.
    pub const VILLAGE: Style = Style(4);
    /// Built-in theme: university buildings among lawns.
    pub const CAMPUS: Style = Style(5);
    /// Built-in theme: abandoned buildings.
    pub const RUIN: Style = Style(6);
}

/// Roof edges are lit or shaded for a fake-3D look.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Shade {
    Flat,
    Light,
    Dark,
}

/// One texel. The `u8`s are variations (colour tone, tree highlights...).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Cell {
    Grass(u8),
    Meadow(u8),
    Forest(u8),
    Field { crop: u8, stripe: bool },
    Hedge,
    /// A dirt farm track.
    Track,
    Park(u8),
    Water(u8),
    Bank,
    Street,
    Avenue,
    Tram,
    Rail { tie: bool },
    Bridge,
    Plaza,
    Yard,
    /// `level` is how built-up the block is, 0 (edge of town) to
    /// [`Cell::MAX_LEVEL`] (district core). Taller buildings come with it.
    Roof { style: Style, shade: Shade, tone: u8, level: u8 },
}

impl Cell {
    pub const MAX_LEVEL: u8 = 7;

    pub fn is_water(self) -> bool {
        matches!(self, Cell::Water(_))
    }

    pub fn is_roof(self) -> bool {
        matches!(self, Cell::Roof { .. })
    }

    pub fn is_road(self) -> bool {
        matches!(self, Cell::Street | Cell::Avenue | Cell::Tram | Cell::Rail { .. } | Cell::Bridge)
    }
}
