//! What one texel of terrain is.

/// Building styles, one per district (from the city file), plus a few
/// special ones around named places.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Style {
    /// Dense old houses with slate and tile roofs (Ville Haute, Grund...).
    OldTown,
    /// City blocks (Gare, Bonnevoie...).
    Urban,
    /// Big glass office towers (Kirchberg, Cloche d'Or).
    Towers,
    /// Detached houses with gardens.
    Suburb,
    /// Small villages along the train line.
    Village,
    /// University buildings among lawns.
    Campus,
    /// Abandoned buildings: broken, dark roofs.
    Ruin,
}

impl Style {
    /// Every style, in declaration order (`style as usize` indexes it).
    pub const ALL: [Style; 7] = [
        Style::OldTown,
        Style::Urban,
        Style::Towers,
        Style::Suburb,
        Style::Village,
        Style::Campus,
        Style::Ruin,
    ];

    pub fn from_id(id: &str) -> Self {
        match id {
            "old_town" => Style::OldTown,
            "towers" => Style::Towers,
            "suburb" => Style::Suburb,
            "village" => Style::Village,
            _ => Style::Urban,
        }
    }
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
