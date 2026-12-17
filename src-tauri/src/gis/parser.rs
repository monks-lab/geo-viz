use crate::gis::validate::{
    extract_valid_coords, validate_feature_collection, validate_payload_size,
    MAX_IMPORT_PAYLOAD_BYTES,
};
use crate::models::FieldSchema;
use geojson::{Feature, FeatureCollection, GeoJson, Value as GeoValue};
use serde_json::Value as JsonValue;
use std::collections::{HashMap, HashSet};

pub struct ParsedGeoData {
    pub feature_count: usize,
    pub geom_types: Vec<String>,
    pub bbox: Option<[f64; 4]>, // [min_lng, min_lat, max_lng, max_lat]
    pub properties_schema: Vec<FieldSchema>,
    pub feature_collection: FeatureCollection,
}

/// Parse a raw GeoJSON string (`FeatureCollection`, `Feature`, or `Geometry`)
/// with strict size, recursion, and coordinate validation.
pub fn parse_geojson_str(raw: &str) -> Result<ParsedGeoData, String> {
    validate_payload_size(raw.len(), MAX_IMPORT_PAYLOAD_BYTES, "GeoJSON payload")?;
    let trimmed = raw.trim_start_matches('\u{feff}').trim();
    if trimmed.is_empty() {
        return Err("GeoJSON payload is empty".into());
    }

    let geojson = trimmed
        .parse::<GeoJson>()
        .map_err(|e| format!("Invalid GeoJSON: {e}"))?;

    let fc = match geojson {
        GeoJson::FeatureCollection(fc) => fc,
        GeoJson::Feature(feature) => FeatureCollection {
            bbox: None,
            features: vec![feature],
            foreign_members: None,
        },
        GeoJson::Geometry(geometry) => FeatureCollection {
            bbox: None,
            features: vec![Feature {
                bbox: None,
                geometry: Some(geometry),
                id: None,
                properties: None,
                foreign_members: None,
            }],
            foreign_members: None,
        },
    };

    analyze_feature_collection(fc)
}

/// Compute schema, geometry types, and bounding box directly from an in-memory
/// `FeatureCollection` without redundant JSON serialize/re-parse roundtrips.
pub fn analyze_feature_collection(fc: FeatureCollection) -> Result<ParsedGeoData, String> {
    validate_feature_collection(&fc)?;

    let mut min_lng = f64::INFINITY;
    let mut min_lat = f64::INFINITY;
    let mut max_lng = f64::NEG_INFINITY;
    let mut max_lat = f64::NEG_INFINITY;
    let mut has_coords = false;

    let mut geom_type_set = HashSet::new();
    let mut property_field_types: HashMap<String, (String, Option<String>)> = HashMap::new();
    let mut scratch_coords: Vec<(f64, f64)> = Vec::new();

    for feature in &fc.features {
        if let Some(ref geom) = feature.geometry {
            let type_name = geometry_type_name(&geom.value);
            geom_type_set.insert(type_name.to_string());

            scratch_coords.clear();
            extract_valid_coords(geom, &mut scratch_coords);
            for &(lng, lat) in &scratch_coords {
                has_coords = true;
                min_lng = min_lng.min(lng);
                min_lat = min_lat.min(lat);
                max_lng = max_lng.max(lng);
                max_lat = max_lat.max(lat);
            }
        }

        if let Some(ref props) = feature.properties {
            for (key, val) in props {
                let (ftype, sample) = match val {
                    JsonValue::Number(n) => ("number".to_string(), Some(n.to_string())),
                    JsonValue::String(s) => ("string".to_string(), Some(s.clone())),
                    JsonValue::Bool(b) => ("boolean".to_string(), Some(b.to_string())),
                    JsonValue::Array(_) => ("array".to_string(), Some("[Array]".to_string())),
                    JsonValue::Object(_) => ("object".to_string(), Some("[Object]".to_string())),
                    JsonValue::Null => ("null".to_string(), None),
                };

                // Upgrade previously observed "null" schema entries once a real value appears.
                match property_field_types.get_mut(key) {
                    Some((existing_type, existing_sample)) => {
                        if existing_type == "null" && ftype != "null" {
                            *existing_type = ftype;
                            *existing_sample = sample;
                        }
                    }
                    None => {
                        property_field_types.insert(key.clone(), (ftype, sample));
                    }
                }
            }
        }
    }

    let bbox = if has_coords {
        Some([min_lng, min_lat, max_lng, max_lat])
    } else {
        None
    };

    let mut properties_schema: Vec<FieldSchema> = property_field_types
        .into_iter()
        .map(|(name, (field_type, sample_value))| FieldSchema {
            name,
            field_type,
            sample_value,
        })
        .collect();
    properties_schema.sort_by(|a, b| a.name.cmp(&b.name));

    let mut geom_types: Vec<String> = geom_type_set.into_iter().collect();
    geom_types.sort();

    let feature_count = fc.features.len();

    Ok(ParsedGeoData {
        feature_count,
        geom_types,
        bbox,
        properties_schema,
        feature_collection: fc,
    })
}

pub fn geometry_type_name(val: &GeoValue) -> &'static str {
    match val {
        GeoValue::Point(_) => "Point",
        GeoValue::MultiPoint(_) => "MultiPoint",
        GeoValue::LineString(_) => "LineString",
        GeoValue::MultiLineString(_) => "MultiLineString",
        GeoValue::Polygon(_) => "Polygon",
        GeoValue::MultiPolygon(_) => "MultiPolygon",
        GeoValue::GeometryCollection(_) => "GeometryCollection",
    }
}
