use crate::gis::validate::{extract_valid_coords, geojson_to_geo};
use geo::Centroid;
use geojson::{Feature, FeatureCollection, Geometry, Value as GeoValue};
use serde_json::Map;

pub fn calculate_centroids(
    fc: &FeatureCollection,
) -> Result<(FeatureCollection, serde_json::Value), String> {
    if fc.features.is_empty() {
        return Err("No features to compute centroids for".to_string());
    }

    let mut output_features = Vec::with_capacity(fc.features.len());

    for (i, feature) in fc.features.iter().enumerate() {
        if let Some(ref geom) = feature.geometry {
            if let Some(centroid_pt) = compute_geom_centroid(geom) {
                let mut props = feature.properties.clone().unwrap_or_else(Map::new);
                props.insert(
                    "centroid_lng".to_string(),
                    serde_json::json!(centroid_pt[0]),
                );
                props.insert(
                    "centroid_lat".to_string(),
                    serde_json::json!(centroid_pt[1]),
                );
                props.insert("source_feature_index".to_string(), serde_json::json!(i));

                output_features.push(Feature {
                    bbox: None,
                    geometry: Some(Geometry::new(GeoValue::Point(centroid_pt))),
                    id: feature.id.clone(),
                    properties: Some(props),
                    foreign_members: None,
                });
            }
        }
    }

    let out_fc = FeatureCollection {
        bbox: None,
        features: output_features,
        foreign_members: None,
    };

    let summary = serde_json::json!({
        "input_features": fc.features.len(),
        "computed_centroids": out_fc.features.len()
    });

    Ok((out_fc, summary))
}

/// Compute the true geometric centroid of any GeoJSON geometry:
/// area-weighted for Polygons (including holes) and MultiPolygons,
/// length-weighted for LineStrings, mean for Points/MultiPoints.
pub fn compute_geom_centroid(geom: &Geometry) -> Option<Vec<f64>> {
    if let Some(geo_geom) = geojson_to_geo(geom) {
        if let Some(pt) = geo_geom.centroid() {
            if pt.x().is_finite() && pt.y().is_finite() {
                return Some(vec![pt.x(), pt.y()]);
            }
        }
    }
    // Fallback for degenerate geometries (e.g. zero-area ring): mean of valid vertices.
    let mut coords = Vec::new();
    extract_valid_coords(geom, &mut coords);
    if coords.is_empty() {
        return None;
    }
    let n = coords.len() as f64;
    let x = coords.iter().map(|c| c.0).sum::<f64>() / n;
    let y = coords.iter().map(|c| c.1).sum::<f64>() / n;
    if x.is_finite() && y.is_finite() {
        Some(vec![x, y])
    } else {
        None
    }
}
