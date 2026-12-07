//! Reviewed bindings between gameplay stops and registered geographic features.
use crate::real::{RealCity, RealPlace};
use tmz_map::Map;
use serde::Deserialize;
use std::{collections::BTreeMap, path::Path};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AnchorPlacement {
    Site,
    Access,
    AreaReference,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AnchorDefinition {
    pub osm_id: String,
    pub expected_name: String,
    pub expected_kind: String,
    pub placement: AnchorPlacement,
    pub note: String,
    #[serde(default)]
    pub references: Vec<String>,
}
pub struct AnchorRegistry(pub BTreeMap<String, AnchorDefinition>);
pub struct ResolvedAnchor<'a> {
    pub game_id: &'a str,
    pub place: &'a RealPlace,
    pub placement: AnchorPlacement,
}
impl AnchorRegistry {
    pub fn load(path: &Path) -> Result<Self, String> {
        let definitions: BTreeMap<String, AnchorDefinition> =
            serde_json::from_slice(&std::fs::read(path).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        for (id, definition) in &definitions {
            if [
                id.as_str(),
                &definition.osm_id,
                &definition.expected_name,
                &definition.expected_kind,
                &definition.note,
            ]
            .iter()
            .any(|s| s.trim().is_empty())
            {
                return Err(format!(
                    "Anchor {id} needs a source ID, expected identity, and review note"
                ));
            }
        }
        Ok(Self(definitions))
    }
    /// Resolve this registry against the supplied map and city.
    /// The host selects the registry appropriate to that city.
    pub fn resolve<'a>(
        &'a self,
        map: &Map,
        city: &'a RealCity,
    ) -> Result<Vec<ResolvedAnchor<'a>>, String> {
        let end = [
            city.origin[0] + (city.width - 1) as f32 * city.step,
            city.origin[1] + (city.height - 1) as f32 * city.step,
        ];
        let mut result = Vec::new();
        for (game_id, definition) in &self.0 {
            if map.node(game_id).is_none() {
                return Err(format!(
                    "Anchor {game_id} does not name a gameplay stop in {}",
                    map.id
                ));
            }
            let matches: Vec<_> = city
                .places
                .iter()
                .filter(|place| place.id == definition.osm_id)
                .collect();
            if matches.len() != 1 {
                return Err(format!(
                    "Anchor {game_id}: expected one {}, found {}; review refreshed source data",
                    definition.osm_id,
                    matches.len()
                ));
            }
            let place = matches[0];
            if place.name != definition.expected_name || place.kind != definition.expected_kind {
                return Err(format!(
                    "Anchor {game_id}: {} changed identity from {} ({}) to {} ({}); review the binding",
                    definition.osm_id,
                    definition.expected_name,
                    definition.expected_kind,
                    place.name,
                    place.kind
                ));
            }
            if !(0..2).all(|i| {
                place.position[i].is_finite()
                    && place.position[i] >= city.origin[i]
                    && place.position[i] <= end[i]
            }) {
                return Err(format!(
                    "Anchor {game_id}: {} is outside the registered city extent",
                    definition.osm_id
                ));
            }
            result.push(ResolvedAnchor {
                game_id,
                place,
                placement: definition.placement,
            });
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn fixture() -> (tmz_map::Map, RealCity, AnchorRegistry) {
        let root = crate::fixtures::root();
        (
            crate::fixtures::map(),
            RealCity::load(&root.join("real_maps/luxembourg.json")).unwrap(),
            AnchorRegistry::load(&root.join("real_maps/game_anchors.json")).unwrap(),
        )
    }
    #[test]
    #[ignore = "requires OVERWORLD_CITY_FIXTURES"]
    fn reviewed_batch_resolves_in_every_chapter_with_explicit_reference_types() {
        let (data, city, registry) = fixture();
        assert_eq!(registry.0.len(), 12);
        for map in [&data] {
            let resolved = registry.resolve(map, &city).unwrap();
            assert_eq!(resolved.len(), 12);
            for anchor in &resolved {
                assert!(!registry.0[anchor.game_id].references.is_empty());
            }
            let get = |id: &str| resolved.iter().find(|anchor| anchor.game_id == id).unwrap();
            assert_eq!(get("cloche_mall").placement, AnchorPlacement::Site);
            assert_eq!(get("cloche_tram").place.name, "Stadion");
            assert_eq!(
                get("pfaffenthal_lift").place.name,
                "Gare Pfaffenthal-Kirchberg"
            );
            assert_eq!(get("limpertsberg").placement, AnchorPlacement::Access);
            assert_eq!(get("place_paris").placement, AnchorPlacement::AreaReference);
            assert_eq!(get("glacis").placement, AnchorPlacement::AreaReference);
            assert!(map.node("cloche_tram").unwrap().name.contains("Stadion"));
            assert!(
                map.node("pfaffenthal_lift")
                    .unwrap()
                    .name
                    .contains("Pfaffenthal–Kirchberg interchange")
            );
            assert!(!resolved.iter().any(|anchor| matches!(
                anchor.game_id,
                "bonnevoie_couch" | "gare_rooms" | "belval" | "thionville"
            )));
        }
    }
    #[test]
    #[ignore = "requires OVERWORLD_CITY_FIXTURES"]
    fn an_existing_osm_id_cannot_silently_change_name_or_feature_kind() {
        let (data, mut city, registry) = fixture();
        let place = city
            .places
            .iter_mut()
            .find(|place| place.id == registry.0["cloche_tram"].osm_id)
            .unwrap();
        place.name = "An unrelated business".into();
        assert!(
            registry
                .resolve(&data, &city)
                .err()
                .unwrap()
                .contains("changed identity")
        );
        let place = city
            .places
            .iter_mut()
            .find(|place| place.id == registry.0["cloche_tram"].osm_id)
            .unwrap();
        place.name = "Stadion".into();
        place.kind = "bicycle_rental".into();
        assert!(
            registry
                .resolve(&data, &city)
                .err()
                .unwrap()
                .contains("changed identity")
        );
    }
    #[test]
    #[ignore = "requires OVERWORLD_CITY_FIXTURES"]
    fn missing_duplicate_and_out_of_bounds_references_are_rejected() {
        let (data, mut city, registry) = fixture();
        let id = registry.0["gare"].osm_id.clone();
        let index = city.places.iter().position(|place| place.id == id).unwrap();
        let original = city.places.remove(index);
        assert!(
            registry
                .resolve(&data, &city)
                .err()
                .unwrap()
                .contains("found 0")
        );
        city.places.push(RealPlace {
            id: original.id.clone(),
            name: original.name.clone(),
            position: original.position,
            kind: original.kind.clone(),
        });
        city.places.push(original);
        assert!(
            registry
                .resolve(&data, &city)
                .err()
                .unwrap()
                .contains("found 2")
        );
        city.places.pop();
        let place = city.places.iter_mut().find(|place| place.id == id).unwrap();
        place.position = [f32::NAN, 0.];
        assert!(
            registry
                .resolve(&data, &city)
                .err()
                .unwrap()
                .contains("outside the registered")
        );
    }
    #[test]
    #[ignore = "requires OVERWORLD_CITY_FIXTURES"]
    fn misspelled_stop_ids_fail_regardless_of_city_name() {
        let (data, city, mut registry) = fixture();
        let mut other = data.clone();
        other.base_city = Some("other_city".into());
        assert_eq!(registry.resolve(&other, &city).unwrap().len(), registry.0.len());
        let definition = registry.0.remove("gare").unwrap();
        registry.0.insert("gare_typo".into(), definition);
        assert!(
            registry
                .resolve(&data, &city)
                .err()
                .unwrap()
                .contains("does not name a gameplay stop")
        );
        let mut map = data.clone();
        map.base_city = Some("other_city".into());
        assert!(registry.resolve(&map, &city).is_err());
    }
}
