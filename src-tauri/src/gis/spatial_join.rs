//! R-tree accelerated spatial join using true `geo::Intersects` predicates.

use crate::gis::validate::{geojson_to_geo, rings_to_geo_polygon, IndexedBox};
use geo::{BoundingRect, Geometry as GeoGeom, Intersects, Polygon as GeoPoly};
use geojson::{Feature, FeatureCollection, Value as GeoValue};
use rayon::prelude::*;
use rstar::{RTree, AABB};
use serde_json::{Map, Value as JsonValue};

pub fn run_spatial_join(
    source_fc: &FeatureCollection,
    target_fc: &FeatureCollection,
) -> Result<(FeatureCollection, JsonValue), String> {
    if source_fc.features.is_empty() {
        return Err("source layer is empty".into());
    }

    let mut target_polys: Vec<(GeoPoly<f64>, Map<String, JsonValue>)> = Vec::new();
    for t in &target_fc.features {
        let Some(geom) = &t.geometry else { continue };
        let props = t.properties.clone().unwrap_or_default();
        match &geom.value {
            GeoValue::Polygon(rings) => {
                if let Some(p) = rings_to_geo_polygon(rings) {
                    target_polys.push((p, props));
                }
            }
            GeoValue::MultiPolygon(polys) => {
                for rings in polys {
                    if let Some(p) = rings_to_geo_polygon(rings) {
                        target_polys.push((p, props.clone()));
                    }
                }
            }
            _ => continue,
        }
    }

    if target_polys.is_empty() {
        return Err("target layer contains no polygon geometry".into());
    }

    let mut joined_fields: Vec<String> = Vec::new();
    for (_, props) in &target_polys {
        for key in props.keys() {
            if !joined_fields.iter().any(|f| f == key) {
                joined_fields.push(key.clone());
            }
        }
    }
    joined_fields.sort();

    let rtree: RTree<IndexedBox> = RTree::bulk_load(
        target_polys
            .iter()
            .enumerate()
            .filter_map(|(i, (p, _))| {
                let r = p.bounding_rect()?;
                Some(IndexedBox::from_corners(
                    [r.min().x, r.min().y],
                    [r.max().x, r.max().y],
                    i,
                ))
            })
            .collect(),
    );

    let out: Vec<Feature> = source_fc
        .features
        .par_iter()
        .map(|feature| {
            let mut new_feature = feature.clone();
            let props = new_feature.properties.get_or_insert_with(Map::new);

            let matched_indices: Vec<usize> = feature
                .geometry
                .as_ref()
                .and_then(geojson_to_geo)
                .and_then(|src_geo| {
                    let rect = src_geo.bounding_rect()?;
                    let env = AABB::from_corners(
                        [rect.min().x, rect.min().y],
                        [rect.max().x, rect.max().y],
                    );
                    let hits: Vec<usize> = rtree
                        .locate_in_envelope_intersecting(env)
                        .filter(|cand| {
                            let target_geom = GeoGeom::Polygon(target_polys[cand.index].0.clone());
                            src_geo.intersects(&target_geom)
                        })
                        .map(|cand| cand.index)
                        .collect();
                    Some(hits)
                })
                .unwrap_or_default();

            props.insert(
                "sj_join_count".into(),
                JsonValue::from(matched_indices.len()),
            );

            for field in &joined_fields {
                let value = if matched_indices.is_empty() {
                    JsonValue::Null
                } else if matched_indices.len() == 1 {
                    target_polys[matched_indices[0]]
                        .1
                        .get(field)
                        .cloned()
                        .unwrap_or(JsonValue::Null)
                } else {
                    // Aggregate numeric matches by mean, or return first non-null for strings
                    let nums: Vec<f64> = matched_indices
                        .iter()
                        .filter_map(|&idx| target_polys[idx].1.get(field)?.as_f64())
                        .filter(|v| v.is_finite())
                        .collect();
                    if !nums.is_empty() && nums.len() == matched_indices.len() {
                        let mean = nums.iter().sum::<f64>() / nums.len() as f64;
                        serde_json::json!((mean * 1000.0).round() / 1000.0)
                    } else {
                        matched_indices
                            .iter()
                            .filter_map(|&idx| target_polys[idx].1.get(field).cloned())
                            .find(|v| !v.is_null())
                            .unwrap_or(JsonValue::Null)
                    }
                };
                props.insert(format!("sj_{field}"), value);
            }

            new_feature
        })
        .collect();

    let joined_count = out
        .iter()
        .filter(|f| {
            f.properties
                .as_ref()
                .and_then(|p| p.get("sj_join_count"))
                .and_then(|v| v.as_i64())
                .unwrap_or(0)
                > 0
        })
        .count();

    let summary = serde_json::json!({
        "source_features": source_fc.features.len(),
        "joined_features": joined_count,
        "unmatched_features": source_fc.features.len().saturating_sub(joined_count),
        "joined_fields": joined_fields,
    });

    Ok((
        FeatureCollection {
            bbox: None,
            features: out,
            foreign_members: None,
        },
        summary,
    ))
}
