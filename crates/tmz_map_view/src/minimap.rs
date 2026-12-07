//! A small north-up overview image: explored ground, then whatever the host
//! marks on it.
use crate::{Exploration, MapBounds};
use bevy::prelude::*;

/// Side of the square minimap image, in pixels.
pub const MINI: usize = 184;

/// Square overview with preserved aspect ratio (letterboxed, north up).
#[derive(Clone, Copy)]
pub struct MiniProjection {
    bounds: MapBounds,
    scale: f32,
    offset: Vec2,
}
impl MiniProjection {
    pub fn new(bounds: MapBounds) -> Self {
        let scale = (MINI as f32 - 12.) / bounds.size().max_element();
        let offset = (Vec2::splat(MINI as f32) - bounds.size() * scale) * 0.5;
        Self {
            bounds,
            scale,
            offset,
        }
    }
    /// World position -> minimap pixel.
    pub fn project(self, p: Vec2) -> Vec2 {
        self.offset + Vec2::new(p.x - self.bounds.min.x, self.bounds.max.y - p.y) * self.scale
    }
    /// Minimap pixel -> world position.
    pub fn unproject(self, p: Vec2) -> Vec2 {
        let local = (p - self.offset) / self.scale;
        Vec2::new(self.bounds.min.x + local.x, self.bounds.max.y - local.y)
    }
}

/// An RGBA minimap being painted. Positions are in world units.
pub struct MinimapImage {
    pub pixels: Vec<u8>,
    pub projection: MiniProjection,
}
impl MinimapImage {
    /// The ground (a 160 x 160 overview such as `CityView::minimap`) dimmed
    /// by what is remembered and nearly black where unexplored, with the map
    /// boundary drawn as a size reference. `None` before anything is revealed.
    pub fn ground(exploration: &Exploration, base: &[[u8; 4]]) -> Option<Self> {
        let bounds = exploration.bounds()?;
        let projection = MiniProjection::new(bounds);
        let mut pixels = vec![0; MINI * MINI * 4];
        for y in 0..MINI {
            for x in 0..MINI {
                let p = projection.unproject(Vec2::new(x as f32, y as f32));
                let index = (y * MINI + x) * 4;
                let color = if bounds.contains(p) {
                    let uv = bounds.uv(p).clamp(Vec2::ZERO, Vec2::splat(0.99999));
                    let source = (1. - uv.y).min(0.99999) * 160.;
                    let source = source as usize * 160 + (uv.x * 160.) as usize;
                    let base = base.get(source).copied().unwrap_or([60, 90, 70, 255]);
                    let brightness = if exploration.visible(p) {
                        0.9
                    } else if exploration.known(p) {
                        0.35
                    } else {
                        0.04
                    };
                    [
                        (base[0] as f32 * brightness) as u8,
                        (base[1] as f32 * brightness) as u8,
                        (base[2] as f32 * brightness) as u8,
                        255,
                    ]
                } else {
                    [8, 13, 23, 255]
                };
                pixels[index..index + 4].copy_from_slice(&color);
            }
        }
        let mut image = MinimapImage { pixels, projection };
        let corners = [
            bounds.min,
            Vec2::new(bounds.max.x, bounds.min.y),
            bounds.max,
            Vec2::new(bounds.min.x, bounds.max.y),
        ];
        for i in 0..4 {
            image.line(corners[i], corners[(i + 1) % 4], [88, 106, 123, 255]);
        }
        Some(image)
    }

    fn pixel(&mut self, p: Vec2, color: [u8; 4]) {
        let x = p.x.round() as i32;
        let y = p.y.round() as i32;
        if x >= 0 && y >= 0 && x < MINI as i32 && y < MINI as i32 {
            let i = (y as usize * MINI + x as usize) * 4;
            self.pixels[i..i + 4].copy_from_slice(&color);
        }
    }
    fn pixel_line(&mut self, a: Vec2, b: Vec2, color: [u8; 4]) {
        let steps = a.distance(b).ceil().min(2000.) as usize;
        for i in 0..=steps {
            self.pixel(a.lerp(b, i as f32 / steps.max(1) as f32), color);
        }
    }

    pub fn line(&mut self, a: Vec2, b: Vec2, color: [u8; 4]) {
        let (a, b) = (self.projection.project(a), self.projection.project(b));
        self.pixel_line(a, b, color);
    }
    /// A filled disc of `radius` pixels.
    pub fn dot(&mut self, at: Vec2, radius: i32, color: [u8; 4]) {
        let p = self.projection.project(at);
        for y in -radius..=radius {
            for x in -radius..=radius {
                if x * x + y * y <= radius * radius {
                    self.pixel(p + Vec2::new(x as f32, y as f32), color);
                }
            }
        }
    }
    /// A plus sign reaching `arm` pixels each way.
    pub fn cross(&mut self, at: Vec2, arm: i32, color: [u8; 4]) {
        let p = self.projection.project(at);
        for i in -arm..=arm {
            self.pixel(p + Vec2::new(i as f32, 0.), color);
            self.pixel(p + Vec2::new(0., i as f32), color);
        }
    }
    /// Street segments, only where both ends are explored.
    pub fn segments(
        &mut self,
        segments: &[[[f32; 3]; 2]],
        exploration: &Exploration,
        color: [u8; 4],
    ) {
        for segment in segments {
            let a = Vec2::new(segment[0][0], segment[0][1]);
            let b = Vec2::new(segment[1][0], segment[1][1]);
            if exploration.known(a) && exploration.known(b) {
                self.line(a, b, color);
            }
        }
    }
    /// The part of the map seen through the screen quad `screen` (corners in
    /// order), on the plane at `height`.
    pub fn view_footprint(
        &mut self,
        camera: &Camera,
        tf: &GlobalTransform,
        screen: [Vec2; 4],
        height: f32,
        color: [u8; 4],
    ) {
        let footprint: Option<Vec<Vec2>> = screen
            .into_iter()
            .map(|screen| {
                let ray = camera.viewport_to_world(tf, screen).ok()?;
                let distance =
                    ray.intersect_plane(Vec3::Z * height, InfinitePlane3d::new(Vec3::Z))?;
                Some(self.projection.project(ray.get_point(distance).truncate()))
            })
            .collect();
        if let Some(points) = footprint {
            for i in 0..4 {
                self.pixel_line(points[i], points[(i + 1) % 4], color);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn explored() -> Exploration {
        let mut exploration = Exploration::default();
        exploration.reveal(
            1,
            "city".into(),
            MapBounds {
                min: Vec2::ZERO,
                max: Vec2::new(4000., 2000.),
            },
            Vec2::new(1000., 1000.),
        );
        exploration
    }

    #[test]
    fn projection_round_trips_and_keeps_north_up() {
        let bounds = explored().bounds().unwrap();
        let projection = MiniProjection::new(bounds);
        let p = Vec2::new(1234., 567.);
        assert!(projection.unproject(projection.project(p)).distance(p) < 0.01);
        assert!(projection.project(bounds.max).y < projection.project(bounds.min).y);
    }

    #[test]
    fn ground_is_bright_in_sight_and_dark_where_unexplored() {
        let exploration = explored();
        let image = MinimapImage::ground(&exploration, &vec![[200, 200, 200, 255]; 160 * 160])
            .unwrap();
        let red_at = |world: Vec2| {
            let p = image.projection.project(world);
            image.pixels[(p.y.round() as usize * MINI + p.x.round() as usize) * 4]
        };
        assert!(red_at(Vec2::new(1000., 1000.)) > 150);
        assert!(red_at(Vec2::new(3500., 300.)) < 20);
        assert!(MinimapImage::ground(&Exploration::default(), &[]).is_none());
    }

    #[test]
    fn marks_land_on_the_projected_pixel() {
        let exploration = explored();
        let mut image = MinimapImage::ground(&exploration, &[]).unwrap();
        let at = Vec2::new(3000., 1500.);
        image.dot(at, 2, [1, 2, 3, 255]);
        let p = image.projection.project(at);
        let i = (p.y.round() as usize * MINI + p.x.round() as usize) * 4;
        assert_eq!(image.pixels[i..i + 4], [1, 2, 3, 255]);
    }
}
