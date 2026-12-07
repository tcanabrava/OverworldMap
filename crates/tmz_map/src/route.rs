//! Route following for 3D maps. The host chooses routes, timing and arrival behavior.
//!
//! ```
//! use std::time::Duration;
//! use tmz_map::route::{Journey, Route};
//!
//! let route = Route::new(vec![[0., 0., 0.], [100., 0., 0.], [100., 50., 0.]]).unwrap();
//! assert_eq!(route.length(), 150.0);
//! assert_eq!(route.sample(0.5), [75., 0., 0.]); // by distance, not by vertex
//!
//! let mut journey = Journey::new(route, "market", Duration::from_secs(3));
//! let mut arrived = None;
//! while arrived.is_none() {
//!     arrived = journey.advance(Duration::from_millis(16));
//!     let [_x, _y, _z] = journey.position(); // draw the piece here
//! }
//! assert_eq!(arrived, Some("market"));
//! assert_eq!(journey.position(), [100., 50., 0.]);
//! ```

pub type Point = [f32; 3];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RouteError {
    Empty,
    NonFinite,
}

#[derive(Debug, Clone)]
pub struct Route {
    points: Vec<Point>,
    distances: Vec<f64>,
}

impl Route {
    pub fn new(points: Vec<Point>) -> Result<Self, RouteError> {
        if points.is_empty() {
            return Err(RouteError::Empty);
        }
        if points.iter().flatten().any(|value| !value.is_finite()) {
            return Err(RouteError::NonFinite);
        }
        let mut distances = Vec::with_capacity(points.len());
        let mut distance = 0.0;
        distances.push(distance);
        for pair in points.windows(2) {
            distance += distance_squared(pair[0], pair[1]).sqrt();
            distances.push(distance);
        }
        Ok(Self { points, distances })
    }

    /// Join ordered road groups whose individual directions may be reversed.
    /// The host supplies the chosen groups and the authoritative endpoints.
    pub fn from_road_groups(
        from: Point,
        to: Point,
        groups: impl IntoIterator<Item = Vec<[Point; 2]>>,
    ) -> Result<Self, RouteError> {
        let mut points = vec![from];
        for group in groups {
            let (Some(first), Some(last)) = (group.first(), group.last()) else {
                continue;
            };
            let current = points[points.len() - 1];
            if distance_squared(current, last[1]) < distance_squared(current, first[0]) {
                points.extend(group.into_iter().rev().flat_map(|[a, b]| [b, a]));
            } else {
                points.extend(group.into_iter().flatten());
            }
        }
        points.push(to);
        points.dedup();
        Self::new(points)
    }

    pub fn points(&self) -> &[Point] {
        &self.points
    }

    pub fn length(&self) -> f64 {
        self.distances[self.distances.len() - 1]
    }

    pub fn sample(&self, progress: f32) -> Point {
        if progress >= 1.0 {
            return self.points[self.points.len() - 1];
        }
        if !progress.is_finite() || progress <= 0.0 || self.length() == 0.0 {
            return self.points[0];
        }
        let distance = self.length() * f64::from(progress);
        let end = self.distances.partition_point(|&value| value < distance);
        let start = end - 1;
        let fraction =
            (distance - self.distances[start]) / (self.distances[end] - self.distances[start]);
        std::array::from_fn(|axis| {
            let from = f64::from(self.points[start][axis]);
            let to = f64::from(self.points[end][axis]);
            (from + (to - from) * fraction) as f32
        })
    }
}

fn distance_squared(a: Point, b: Point) -> f64 {
    a.into_iter()
        .zip(b)
        .map(|(a, b)| (f64::from(a) - f64::from(b)).powi(2))
        .sum()
}

/// A host-approved journey. Calling `advance` yields its destination once on arrival.
#[derive(Debug, Clone)]
pub struct Journey<Id> {
    route: Route,
    remaining: Option<Id>,
    elapsed: std::time::Duration,
    duration: std::time::Duration,
}

impl<Id> Journey<Id> {
    pub fn new(route: Route, destination: Id, duration: std::time::Duration) -> Self {
        Self {
            route,
            remaining: Some(destination),
            elapsed: std::time::Duration::ZERO,
            duration,
        }
    }

    pub fn progress(&self) -> f32 {
        if self.duration.is_zero() {
            return 1.0;
        }
        (self.elapsed.as_secs_f64() / self.duration.as_secs_f64()) as f32
    }

    pub fn position(&self) -> Point {
        self.route.sample(self.progress())
    }

    pub fn advance(&mut self, delta: std::time::Duration) -> Option<Id> {
        self.elapsed = self.elapsed.saturating_add(delta).min(self.duration);
        if self.elapsed == self.duration {
            self.remaining.take()
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn city_routes_keep_corners_and_sample_by_distance() {
        // Same reversed-segment shape used by HostileTakeover's travel adapter.
        let route = Route::from_road_groups(
            [0., 0., 0.],
            [3., 4., 0.],
            [
                vec![[[3., 0., 0.], [0., 0., 0.]]],
                vec![[[3., 4., 0.], [3., 0., 0.]]],
            ],
        )
        .unwrap();
        assert_eq!(route.length(), 7.);
        assert_eq!(route.points(), &[[0., 0., 0.], [3., 0., 0.], [3., 4., 0.]]);
        assert_eq!(route.sample(0.5), [3., 0.5, 0.]);
    }

    #[test]
    fn motherboard_journey_arrives_once() {
        let route = Route::new(vec![[0., 0., 0.], [0., 0., 4.], [4., 0., 4.]]).unwrap();
        let mut journey = Journey::new(route, "konqui-company", Duration::from_secs(2));
        assert_eq!(journey.advance(Duration::from_secs(1)), None);
        assert_eq!(journey.position(), [0., 0., 4.]);
        assert_eq!(
            journey.advance(Duration::from_secs(1)),
            Some("konqui-company")
        );
        assert_eq!(journey.position(), [4., 0., 4.]);
        assert_eq!(journey.advance(Duration::from_secs(1)), None);
    }
}
