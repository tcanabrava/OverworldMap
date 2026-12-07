//! Perspective camera motion in map coordinates (XY plane, Z up).
use crate::route::Point;
use std::time::Duration;

#[derive(Debug, Clone, Copy)]
pub struct CameraPose {
    pub eye: Point,
    pub target: Point,
    pub up: Point,
}

/// Zoom is measured in world units per vertical pixel at the focus plane.
/// Hosts provide bounds, target, tilt and viewport size for their own map.
#[derive(Debug, Clone)]
pub struct CameraRig {
    focus: Point,
    zoom: f32,
}

impl CameraRig {
    pub fn new(focus: Point, zoom: f32) -> Self {
        assert!(focus.iter().all(|value| value.is_finite()));
        assert!(zoom.is_finite() && zoom > 0.0);
        Self { focus, zoom }
    }

    /// Follow the host's target without changing its route or input policy.
    pub fn follow(
        &mut self,
        mut target: Point,
        zoom: f32,
        bounds: Option<[[f32; 2]; 2]>,
        delta: Duration,
    ) {
        if let Some([min, max]) = bounds {
            for axis in 0..2 {
                if min[axis].is_finite() && max[axis].is_finite() && min[axis] <= max[axis] {
                    target[axis] = target[axis].clamp(min[axis], max[axis]);
                    self.focus[axis] = self.focus[axis].clamp(min[axis], max[axis]);
                }
            }
        }
        let seconds = delta.as_secs_f32();
        let follow = 1.0 - (-6.0 * seconds).exp();
        for (focus, target) in self.focus.iter_mut().zip(target) {
            if target.is_finite() {
                *focus = *focus * (1.0 - follow) + target * follow;
            }
        }
        if zoom.is_finite() && zoom > 0.0 {
            self.zoom = (self.zoom.ln()
                + (zoom.ln() - self.zoom.ln()) * (1.0 - (-12.0 * seconds).exp()))
            .exp();
        }
    }

    pub fn pose(&self, viewport_height: f32, vertical_fov: f32, tilt: f32) -> Option<CameraPose> {
        if !viewport_height.is_finite()
            || viewport_height <= 0.0
            || !(0.0 < vertical_fov && vertical_fov < std::f32::consts::PI)
            || !(0.0..std::f32::consts::FRAC_PI_2).contains(&tilt)
        {
            return None;
        }
        let distance = viewport_height * self.zoom / (2.0 * (vertical_fov * 0.5).tan());
        let (sin, cos) = tilt.sin_cos();
        let [x, y, z] = self.focus;
        let eye = [x, y - sin * distance, z + cos * distance];
        eye.iter()
            .all(|value| value.is_finite())
            .then_some(CameraPose {
                eye,
                target: self.focus,
                up: [0.0, cos, sin],
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::f32::consts::FRAC_PI_3;

    #[test]
    fn overhead_view_centres_the_destination() {
        let rig = CameraRig::new([2., 4., 8.], 1.);
        let pose = rig.pose(600., FRAC_PI_3, 0.).unwrap();
        assert_eq!(pose.target, [2., 4., 8.]);
        assert_eq!(pose.eye[..2], pose.target[..2]);
        assert_eq!(pose.up, [0., 1., 0.]);
        assert!(pose.eye[2] > pose.target[2]);
    }

    #[test]
    fn tilted_view_follows_a_bounded_target() {
        let mut rig = CameraRig::new([0., 0., 0.], 1.);
        rig.follow(
            [25., -12., 3.],
            0.5,
            Some([[0., 0.], [10., 10.]]),
            Duration::from_secs(10),
        );
        let pose = rig.pose(720., FRAC_PI_3, 0.6).unwrap();
        assert_eq!(pose.target, [10., 0., 3.]);
        assert!(pose.eye[1] < pose.target[1] && pose.eye[2] > pose.target[2]);
        assert!(rig.pose(0., FRAC_PI_3, 0.6).is_none());
    }
}
