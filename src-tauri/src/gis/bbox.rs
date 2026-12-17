use crate::gis::validate::{coords_bbox, extract_valid_coords};
use geojson::{Feature, FeatureCollection, Geometry, Value as GeoValue};
use serde_json::Map;

pub fn calculate_bounding_boxes(
    fc: &FeatureCollection,
    per_feature: bool,
) -> Result<(FeatureCollection, serde_json::Value), String> {
    if fc.features.is_empty() {
        return Err("Dataset contains no features".to_string());
    }

    let mut output_features = Vec::new();

    if per_feature {
        for (i, feature) in fc.features.iter().enumerate() {
            if let Some(ref geom) = feature.geometry {
                let mut coords = Vec::new();
                extract_valid_coords(geom, &mut coords);

                if let Some(bbox) = coords_bbox(&coords) {
                    let poly = bbox_to_polygon(&bbox);
                    let mut props = feature.properties.clone().unwrap_or_else(Map::new);
                    props.insert("bbox_min_lng".to_string(), serde_json::json!(bbox[0]));
                    props.insert("bbox_min_lat".to_string(), serde_json::json!(bbox[1]));
                    props.insert("bbox_max_lng".to_string(), serde_json::json!(bbox[2]));
                    props.insert("bbox_max_lat".to_string(), serde_json::json!(bbox[3]));
                    props.insert("source_feature_idx".to_string(), serde_json::json!(i));

                    output_features.push(Feature {
                        bbox: Some(vec![bbox[0], bbox[1], bbox[2], bbox[3]]),
                        geometry: Some(Geometry::new(GeoValue::Polygon(poly))),
                        id: feature.id.clone(),
                        properties: Some(props),
                        foreign_members: None,
                    });
                }
            }
        }
    } else {
        let mut all_coords = Vec::new();
        for feature in &fc.features {
            if let Some(ref geom) = feature.geometry {
                extract_valid_coords(geom, &mut all_coords);
            }
        }

        if let Some(bbox) = coords_bbox(&all_coords) {
            let poly = bbox_to_polygon(&bbox);
            let mut props = Map::new();
            props.insert(
                "name".to_string(),
                serde_json::json!("Layer Extent Bounding Box"),
            );
            props.insert("min_lng".to_string(), serde_json::json!(bbox[0]));
            props.insert("min_lat".to_string(), serde_json::json!(bbox[1]));
            props.insert("max_lng".to_string(), serde_json::json!(bbox[2]));
            props.insert("max_lat".to_string(), serde_json::json!(bbox[3]));
            props.insert(
                "width_deg".to_string(),
                serde_json::json!(bbox[2] - bbox[0]),
            );
            props.insert(
                "height_deg".to_string(),
                serde_json::json!(bbox[3] - bbox[1]),
            );

            output_features.push(Feature {
                bbox: Some(vec![bbox[0], bbox[1], bbox[2], bbox[3]]),
                geometry: Some(Geometry::new(GeoValue::Polygon(poly))),
                id: None,
                properties: Some(props),
                foreign_members: None,
            });
        } else {
            return Err("Failed to calculate layer bounds".to_string());
        }
    }

    let out_fc = FeatureCollection {
        bbox: None,
        features: output_features,
        foreign_members: None,
    };

    let enclosed_area_sqkm = crate::gis::metrics::collection_spherical_area_sqkm(&out_fc);
    let summary = serde_json::json!({
        "input_features": fc.features.len(),
        "output_bboxes": out_fc.features.len(),
        "mode": if per_feature { "per_feature" } else { "unified_layer" },
        "enclosed_area_sqkm": enclosed_area_sqkm
    });

    Ok((out_fc, summary))
}

fn bbox_to_polygon(bbox: &[f64; 4]) -> Vec<Vec<Vec<f64>>> {
    let (min_x, min_y, max_x, max_y) = (bbox[0], bbox[1], bbox[2], bbox[3]);
    let ring = vec![
        vec![min_x, min_y],
        vec![max_x, min_y],
        vec![max_x, max_y],
        vec![min_x, max_y],
        vec![min_x, min_y],
    ];
    vec![ring]
}
