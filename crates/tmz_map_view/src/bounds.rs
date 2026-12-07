//! A rectangle of the map in world units.
use bevy::prelude::*;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MapBounds {
    pub min: Vec2,
    pub max: Vec2,
}
impl MapBounds {
    pub fn size(self) -> Vec2 {
        self.max - self.min
    }
    pub fn uv(self, p: Vec2) -> Vec2 {
        (p - self.min) / self.size()
    }
    pub fn point(self, uv: Vec2) -> Vec2 {
        self.min + uv * self.size()
    }
    pub fn contains(self, p: Vec2) -> bool {
        p.cmpge(self.min).all() && p.cmple(self.max).all()
    }
}

/// Map (JSON, y down) → world (y up).
pub fn world(pos: [f32; 2]) -> Vec2 {
    Vec2::new(pos[0], -pos[1])
}
