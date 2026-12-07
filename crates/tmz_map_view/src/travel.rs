//! A piece hopping along a street path. The host decides when a journey
//! starts and which path it takes; this only presents it.
use bevy::prelude::*;
#[derive(Resource, Default)]
pub struct TravelMotion {
    pub position: Option<Vec3>,
    route: Option<tmz_map::route::Route>,
    elapsed: f32,
    duration: f32,
    hops: f32,
    reveal_elapsed: f32,
    pub reveal_due: bool,
}
impl TravelMotion {
    pub fn busy(&self) -> bool {
        self.elapsed < self.duration
    }
    /// Puts the piece at `position` with no journey in progress.
    pub fn place(&mut self, position: Vec3) {
        self.position = Some(position);
        self.route = None;
        self.elapsed = 0.;
        self.duration = 0.;
    }
    /// Starts a journey along `path` (see [`order_travel_path`]).
    pub fn start(&mut self, path: Vec<Vec3>) {
        self.position = path.first().copied();
        self.route =
            tmz_map::route::Route::new(path.into_iter().map(|point| point.to_array()).collect())
                .ok();
        let length = self
            .route
            .as_ref()
            .map_or(0.0, |route| route.length() as f32);
        self.elapsed = 0.;
        self.duration = if length < 0.01 {
            0.
        } else {
            (0.35 + length / 180.).clamp(0.4, 4.)
        };
        self.hops = (length / 35.).ceil().clamp(2., 20.);
    }
    /// Moves the piece and decides whether the host should reveal the map
    /// around it now (`reveal_due`): at most every 0.08 s while travelling.
    pub fn tick(&mut self, dt: f32) {
        self.advance(dt);
        self.reveal_elapsed += dt;
        self.reveal_due = !self.busy() || self.reveal_elapsed >= 0.08;
        if self.reveal_due {
            self.reveal_elapsed = 0.;
        }
    }
    fn advance(&mut self, dt: f32) {
        if !self.busy() {
            return;
        }
        self.elapsed = (self.elapsed + dt.max(0.)).min(self.duration);
        if !self.busy() {
            self.position = self
                .route
                .as_ref()
                .map(|route| Vec3::from(route.sample(1.0)));
            return;
        }
        let step = self.elapsed / self.duration * self.hops;
        let part = step.fract();
        let eased = part * part * (3. - 2. * part);
        let progress = (step.floor() + eased) / self.hops;
        let base = Vec3::from(self.route.as_ref().expect("active route").sample(progress));
        self.position = Some(base + Vec3::Z * (part * std::f32::consts::PI).sin() * 4.);
    }
}
/// Each cached road may be stored in either direction. Preserve its intermediate corners.
pub fn order_travel_path(from: Vec3, to: Vec3, groups: Vec<Vec<[[f32; 3]; 2]>>) -> Vec<Vec3> {
    let mut result = vec![from];
    for group in groups {
        if group.is_empty() {
            continue;
        }
        let current = *result.last().unwrap();
        let reverse = current.distance_squared(Vec3::from(group.last().unwrap()[1]))
            < current.distance_squared(Vec3::from(group[0][0]));
        let segments: Vec<_> = if reverse {
            group.into_iter().rev().map(|s| [s[1], s[0]]).collect()
        } else {
            group
        };
        for segment in segments {
            for point in segment.map(Vec3::from) {
                if result.last().unwrap().distance_squared(point) > 0.001 {
                    result.push(point);
                }
            }
        }
    }
    if result.last().unwrap().distance_squared(to) > 0.001 {
        result.push(to);
    }
    if result.len() == 1 {
        result.push(to);
    }
    result
}
#[derive(Component)]
pub struct MovingPlayerMarker;
pub fn position_moving_player(
    motion: Res<TravelMotion>,
    mut markers: Query<&mut Transform, With<MovingPlayerMarker>>,
) {
    if let Some(position) = motion.position {
        for mut transform in &mut markers {
            if transform.translation != position {
                transform.translation = position;
            }
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn each_small_hop_lands_on_the_sloped_route() {
        let mut motion = TravelMotion::default();
        motion.start(vec![Vec3::new(0., 0., 10.), Vec3::new(100., 0., 30.)]);
        let half_hop = motion.duration / motion.hops / 2.;
        for _ in 0..motion.hops as usize {
            motion.advance(half_hop);
            let position = motion.position.unwrap();
            let surface = 10. + position.x * 0.2;
            assert!((position.z - surface - 4.).abs() < 0.001);
            motion.advance(half_hop);
            let position = motion.position.unwrap();
            assert!((position.z - (10. + position.x * 0.2)).abs() < 0.001);
        }
    }
    #[test]
    fn moving_marker_follows_the_hopping_position_without_a_fog_height_lift() {
        let mut app = App::new();
        let mut motion = TravelMotion::default();
        motion.start(vec![Vec3::ZERO, Vec3::new(100., 0., 0.)]);
        motion.tick(0.1);
        let position = motion.position.unwrap();
        app.insert_resource(motion)
            .insert_resource(crate::CameraControl {
                ground_height: 200.,
                ..default()
            })
            .add_systems(Update, position_moving_player);
        let marker = app
            .world_mut()
            .spawn((MovingPlayerMarker, Transform::default()))
            .id();
        app.update();
        let shown = app.world().get::<Transform>(marker).unwrap().translation;
        assert_eq!(shown.truncate(), position.truncate());
        assert_eq!(shown.z, position.z);
        assert!(shown.z <= 4.);
        assert_eq!(
            app.world().resource::<TravelMotion>().position,
            Some(position)
        );
        app.world_mut()
            .resource_mut::<TravelMotion>()
            .place(position);
        app.update();
        assert_eq!(
            app.world().get::<Transform>(marker).unwrap().translation,
            position
        );
    }
    #[test]
    fn path_keeps_street_corners_and_orients_reverse_roads() {
        let path = order_travel_path(
            Vec3::ZERO,
            Vec3::new(100., 100., 0.),
            vec![
                vec![[[100., 0., 0.], [0., 0., 0.]]],
                vec![[[100., 100., 0.], [100., 0., 0.]]],
            ],
        );
        assert_eq!(
            path,
            vec![
                Vec3::ZERO,
                Vec3::new(100., 0., 0.),
                Vec3::new(100., 100., 0.)
            ]
        );
        let route =
            tmz_map::route::Route::new(path.into_iter().map(|point| point.to_array()).collect())
                .unwrap();
        assert_eq!(route.sample(0.75), [100., 50., 0.]);
    }
    #[test]
    fn piece_hops_and_lands_exactly_without_overshooting() {
        let mut motion = TravelMotion::default();
        motion.start(vec![Vec3::ZERO, Vec3::new(100., 0., 0.)]);
        motion.advance(0.06);
        assert!(motion.busy());
        let p = motion.position.unwrap();
        assert!(p.x > 0. && p.x < 100. && p.z > 0.);
        motion.advance(100.);
        assert!(!motion.busy());
        assert_eq!(motion.position, Some(Vec3::new(100., 0., 0.)));
    }
}
