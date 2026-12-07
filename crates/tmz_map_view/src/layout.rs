//! Stable screen-space label placement and zoom policy, independent of rendering.
use crate::STREET_LABEL_ZOOM;
use bevy::prelude::*;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MapRole {
    Player,
    Selected,
    /// Something dangerous standing on the map.
    Threat,
    Goal,
    Home,
    /// A notable, non-hostile character.
    Character,
    Reachable,
    Landmark,
    Place,
    Notice,
    Street,
}
impl MapRole {
    pub fn priority(self) -> u8 {
        match self {
            Self::Player => 100,
            Self::Selected => 95,
            Self::Threat => 90,
            Self::Goal => 85,
            Self::Home => 80,
            Self::Character => 75,
            Self::Reachable => 65,
            Self::Landmark => 60,
            Self::Place => 40,
            Self::Notice => 25,
            Self::Street => 10,
        }
    }
    pub fn marker_visible(self, zoom: f32) -> bool {
        match self {
            Self::Place => zoom <= 1.7,
            Self::Street => zoom < STREET_LABEL_ZOOM,
            _ => true,
        }
    }
    pub fn label_visible(self, zoom: f32) -> bool {
        match self {
            Self::Street | Self::Notice => zoom < STREET_LABEL_ZOOM,
            Self::Place => zoom <= 1.7,
            Self::Reachable => zoom <= 1.45,
            _ => true,
        }
    }
    pub fn radius(self) -> f32 {
        match self {
            Self::Player => 14.,
            Self::Selected => 12.,
            Self::Threat => 12.,
            Self::Goal | Self::Home | Self::Character => 9.,
            Self::Landmark => 7.,
            Self::Place => 6.,
            Self::Reachable => 5.,
            Self::Street | Self::Notice => 3.,
        }
    }
}

#[derive(Component)]
pub struct MapUiBlocker;
#[derive(Component)]
pub struct MapMarker {
    pub role: MapRole,
}

#[derive(Debug, Clone)]
pub struct LabelCandidate {
    pub id: String,
    pub anchor: Vec2,
    pub size: Vec2,
    pub preferred: Vec2,
    pub previous: Option<Vec2>,
    pub role: MapRole,
}
#[derive(Debug)]
pub struct LabelPlacement {
    pub id: String,
    pub rect: Rect,
}
fn overlaps(a: Rect, b: Rect) -> bool {
    a.min.x < b.max.x && a.max.x > b.min.x && a.min.y < b.max.y && a.max.y > b.min.y
}
fn padded(rect: Rect, padding: f32) -> Rect {
    Rect {
        min: rect.min - Vec2::splat(padding),
        max: rect.max + Vec2::splat(padding),
    }
}
fn fits(rect: Rect, viewport: Rect, occupied: &[Rect]) -> bool {
    rect.min.cmpge(viewport.min).all()
        && rect.max.cmple(viewport.max).all()
        && !occupied
            .iter()
            .any(|other| overlaps(padded(rect, 3.), *other))
}

/// Place the most important labels first. Lower-priority labels yield instead
/// of colliding. Reuse a valid previous offset to avoid jitter while panning.
pub fn place_labels(
    mut candidates: Vec<LabelCandidate>,
    viewport: Rect,
    reserved: &[Rect],
) -> Vec<LabelPlacement> {
    candidates.sort_by(|a, b| {
        b.role
            .priority()
            .cmp(&a.role.priority())
            .then(a.id.cmp(&b.id))
    });
    let mut occupied = reserved.to_vec();
    let mut result = Vec::new();
    for candidate in candidates {
        if !viewport.contains(candidate.anchor)
            || !candidate.anchor.is_finite()
            || !candidate.size.is_finite()
        {
            continue;
        }
        let mut offsets = Vec::new();
        if let Some(previous) = candidate.previous {
            offsets.push(previous);
        }
        offsets.push(candidate.preferred);
        let step = candidate.size.y + 7.;
        for row in 0..5 {
            for dy in [
                candidate.preferred.y + row as f32 * step,
                -candidate.size.y - 12. - row as f32 * step,
            ] {
                offsets.push(Vec2::new(12., dy));
                offsets.push(Vec2::new(-candidate.size.x - 12., dy));
            }
        }
        // A crowded high-priority stop may use a wider band, still with a
        // leader line. Ordinary places simply yield to nearby important ones.
        if candidate.role.priority() >= 75 {
            for row in -7..=7 {
                offsets.push(Vec2::new(36., row as f32 * step));
                offsets.push(Vec2::new(-candidate.size.x - 36., row as f32 * step));
            }
        }
        if let Some(rect) = offsets
            .into_iter()
            .map(|offset| {
                Rect::from_corners(
                    candidate.anchor + offset,
                    candidate.anchor + offset + candidate.size,
                )
            })
            .find(|rect| fits(*rect, viewport, &occupied))
        {
            occupied.push(rect);
            result.push(LabelPlacement {
                id: candidate.id,
                rect,
            });
        }
    }
    result
}

/// Convert transformed UI bounds (physical pixels) into logical screen space.
pub fn ui_bounds(node: &ComputedNode, transform: &UiGlobalTransform) -> Rect {
    let half = node.size() * 0.5;
    let mut lo = Vec2::splat(f32::MAX);
    let mut hi = Vec2::splat(f32::MIN);
    for corner in [
        Vec2::new(-half.x, -half.y),
        Vec2::new(half.x, -half.y),
        Vec2::new(half.x, half.y),
        Vec2::new(-half.x, half.y),
    ] {
        let p = transform.transform_point2(corner) * node.inverse_scale_factor();
        lo = lo.min(p);
        hi = hi.max(p);
    }
    Rect::from_corners(lo, hi)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{MAX_ZOOM, MIN_ZOOM};
    fn viewport() -> Rect {
        Rect::from_corners(Vec2::ZERO, Vec2::splat(600.))
    }
    fn candidate(id: &str, role: MapRole) -> LabelCandidate {
        LabelCandidate {
            id: id.into(),
            role,
            anchor: Vec2::splat(250.),
            size: Vec2::new(150., 25.),
            preferred: Vec2::new(12., 20.),
            previous: None,
        }
    }
    #[test]
    fn overview_keeps_navigation_landmarks_and_threats_but_removes_local_clutter() {
        for role in [
            MapRole::Player,
            MapRole::Selected,
            MapRole::Threat,
            MapRole::Goal,
            MapRole::Home,
            MapRole::Landmark,
        ] {
            assert!(role.marker_visible(MAX_ZOOM));
            assert!(role.label_visible(MAX_ZOOM));
        }
        assert!(!MapRole::Place.marker_visible(MAX_ZOOM));
        assert!(!MapRole::Street.marker_visible(1.));
        assert!(MapRole::Place.label_visible(1.));
        assert!(MapRole::Street.label_visible(MIN_ZOOM));
        assert!(MapRole::Reachable.marker_visible(MAX_ZOOM));
        assert!(!MapRole::Reachable.label_visible(MAX_ZOOM));
    }
    #[test]
    fn dense_labels_do_not_overlap_and_priority_does_not_depend_on_entity_order() {
        let candidates = vec![
            candidate("ordinary", MapRole::Place),
            candidate("enemy", MapRole::Threat),
            candidate("player", MapRole::Player),
            candidate("selected", MapRole::Selected),
        ];
        let placed = place_labels(candidates.clone(), viewport(), &[]);
        assert_eq!(placed[0].id, "player");
        assert_eq!(placed[1].id, "selected");
        for (i, a) in placed.iter().enumerate() {
            for b in &placed[i + 1..] {
                assert!(!overlaps(a.rect, b.rect));
            }
        }
        let mut reversed = candidates;
        reversed.reverse();
        let other = place_labels(reversed, viewport(), &[]);
        for (a, b) in placed.iter().zip(other) {
            assert_eq!(a.id, b.id);
            assert_eq!(a.rect, b.rect);
        }
    }
    #[test]
    fn hud_panels_and_cards_are_reserved_and_labels_stay_inside_the_map() {
        let reserved = [Rect::from_corners(
            Vec2::new(260., 0.),
            Vec2::new(600., 600.),
        )];
        let placed = place_labels(
            vec![candidate("selected", MapRole::Selected)],
            viewport(),
            &reserved,
        );
        assert_eq!(placed.len(), 1);
        assert!(placed[0].rect.max.x <= 260.);
        assert!(!overlaps(placed[0].rect, reserved[0]));
        assert!(
            place_labels(
                vec![candidate("ordinary", MapRole::Place)],
                viewport(),
                &[viewport()]
            )
            .is_empty()
        );
    }
    #[test]
    fn previous_offset_is_stable_until_it_conflicts_with_an_important_label() {
        let mut place = candidate("place", MapRole::Place);
        place.previous = Some(Vec2::new(-180., 40.));
        let first = place_labels(vec![place.clone()], viewport(), &[]);
        assert_eq!(first[0].rect.min, place.anchor + place.previous.unwrap());
        let mut player = candidate("player", MapRole::Player);
        player.preferred = place.previous.unwrap();
        let next = place_labels(vec![place, player], viewport(), &[]);
        assert_eq!(next[0].id, "player");
        assert!(!overlaps(next[0].rect, next[1].rect));
    }
    #[test]
    fn offscreen_or_invalid_anchors_do_not_leave_labels_at_the_screen_edge() {
        let mut offscreen = candidate("offscreen", MapRole::Threat);
        offscreen.anchor = Vec2::new(-1., 200.);
        let mut invalid = candidate("invalid", MapRole::Selected);
        invalid.anchor = Vec2::splat(f32::NAN);
        assert!(place_labels(vec![offscreen, invalid], viewport(), &[]).is_empty());
    }
}
