use crate::gis::centroid::compute_geom_centroid;
use crate::gis::metrics::haversine_distance;
use crate::gis::validate::coord_xy;
use geojson::{Feature, FeatureCollection, Geometry, Value as GeoValue};
use rayon::prelude::*;
use rstar::{primitives::GeomWithData, RTree};
use serde_json::Map;

type PointWithProps = (f64, f64, Option<Map<String, serde_json::Value>>);

pub fn calculate_nearest_neighbors(
    source_fc: &FeatureCollection,
    target_fc: Option<&FeatureCollection>,
) -> Result<(FeatureCollection, serde_json::Value), String> {
    let source_points = extract_points_with_props(source_fc);
    if source_points.is_empty() {
        return Err("Source layer contains no valid point coordinates".to_string());
    }

    let is_self = target_fc.is_none();
    let target_points = if let Some(tfc) = target_fc {
        extract_points_with_props(tfc)
    } else {
        source_points.clone()
    };

    if target_points.is_empty() {
        return Err("Target layer contains no valid point coordinates".to_string());
    }

    // Build an R-tree over target points for O(N log M) nearest-neighbor search.
    let tree_items: Vec<GeomWithData<[f64; 2], usize>> = target_points
        .iter()
        .enumerate()
        .map(|(i, &(lng, lat, _))| GeomWithData::new([lng, lat], i))
        .collect();
    let rtree = RTree::bulk_load(tree_items);

    let results: Vec<(Feature, f64)> = source_points
        .par_iter()
        .enumerate()
        .filter_map(|(s_idx, (s_lng, s_lat, s_props))| {
            // Inspect nearest candidates by Euclidean degree distance and verify exact haversine.
            let mut best_dist = f64::INFINITY;
            let mut best_t_idx: Option<usize> = None;

            for cand in rtree.nearest_neighbor_iter([*s_lng, *s_lat]) {
                let t_idx = cand.data;
                if is_self && s_idx == t_idx {
                    continue;
                }
                let (t_lng, t_lat, _) = &target_points[t_idx];
                let d = haversine_distance(&[*s_lng, *s_lat], &[*t_lng, *t_lat]);
                if d < best_dist {
                    best_dist = d;
                    best_t_idx = Some(t_idx);
                }
                // After checking a small local neighborhood, Euclidean lower bound guarantees optimality.
                let deg_dx = (t_lng - s_lng).abs();
                let deg_dy = (t_lat - s_lat).abs();
                let min_possible_m = deg_dy * 110_540.0;
                if best_t_idx.is_some()
                    && (min_possible_m > best_dist
                        || (deg_dx > 0.0
                            && deg_dx
                                * 111_320.0
                                * s_lat
                                    .to_radians()
                                    .cos()
                                    .abs()
                                    .min(t_lat.to_radians().cos().abs())
                                > best_dist * 1.5))
                {
                    break;
                }
            }

            let t_idx = best_t_idx?;
            let (t_lng, t_lat, t_props) = &target_points[t_idx];

            let mut props = Map::new();
            props.insert(
                "distance_meters".to_string(),
                serde_json::json!((best_dist * 10.0).round() / 10.0),
            );
            props.insert(
                "distance_km".to_string(),
                serde_json::json!((best_dist / 1000.0 * 100.0).round() / 100.0),
            );
            props.insert("source_index".to_string(), serde_json::json!(s_idx));
            props.insert("target_index".to_string(), serde_json::json!(t_idx));

            if let Some(sp) = s_props {
                for (k, v) in sp {
                    props.insert(format!("src_{k}"), v.clone());
                }
            }
            if let Some(tp) = t_props {
                for (k, v) in tp {
                    props.insert(format!("tgt_{k}"), v.clone());
                }
            }

            let line = vec![vec![*s_lng, *s_lat], vec![*t_lng, *t_lat]];
            let feature = Feature {
                bbox: None,
                geometry: Some(Geometry::new(GeoValue::LineString(line))),
                id: None,
                properties: Some(props),
                foreign_members: None,
            };
            Some((feature, best_dist))
        })
        .collect();

    let (connection_lines, distances): (Vec<Feature>, Vec<f64>) = results.into_iter().unzip();

    let out_fc = FeatureCollection {
        bbox: None,
        features: connection_lines,
        foreign_members: None,
    };

    let (avg_dist, min_dist, max_dist) = if distances.is_empty() {
        (0.0, 0.0, 0.0)
    } else {
        let sum: f64 = distances.iter().sum();
        let min = distances.iter().copied().fold(f64::INFINITY, f64::min);
        let max = distances.iter().copied().fold(f64::NEG_INFINITY, f64::max);
        (sum / distances.len() as f64, min, max)
    };

    let summary = serde_json::json!({
        "connections_count": out_fc.features.len(),
        "avg_distance_km": (avg_dist / 1000.0 * 100.0).round() / 100.0,
        "min_distance_km": (min_dist / 1000.0 * 100.0).round() / 100.0,
        "max_distance_km": (max_dist / 1000.0 * 100.0).round() / 100.0
    });

    Ok((out_fc, summary))
}

fn extract_points_with_props(fc: &FeatureCollection) -> Vec<PointWithProps> {
    let mut list = Vec::new();
    for f in &fc.features {
        if let Some(ref geom) = f.geometry {
            match &geom.value {
                GeoValue::Point(c) => {
                    if let Some((x, y)) = coord_xy(c) {
                        list.push((x, y, f.properties.clone()));
                    }
                }
                GeoValue::MultiPoint(pts) => {
                    for p in pts {
                        if let Some((x, y)) = coord_xy(p) {
                            list.push((x, y, f.properties.clone()));
                        }
                    }
                }
                _ => {
                    if let Some(c) = compute_geom_centroid(geom) {
                        list.push((c[0], c[1], f.properties.clone()));
                    }
                }
            }
        }
    }
    list
}
