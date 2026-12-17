//! Dataset ingestion and layer provisioning.
//!
//! Runs parsing and base64 decoding on `tokio::task::spawn_blocking` and
//! persists dataset + styled layer atomically in one SQLite transaction.

use crate::db::AppDb;
use crate::error::{AppError, AppResult};
use crate::gis::format_convert::{csv_to_geojson, wkt_to_geojson};
use crate::gis::parser::{analyze_feature_collection, parse_geojson_str, ParsedGeoData};
use crate::gis::shapefile_reader::parse_shapefile_bytes;
use crate::gis::validate::{
    now_rfc3339, validate_payload_size, MAX_BASE64_PAYLOAD_BYTES, MAX_IMPORT_PAYLOAD_BYTES,
};
use crate::models::{DatasetDetail, Layer, LayerStyle};
use uuid::Uuid;

/// Ingestion formats accepted by the backend pipeline.
pub const SUPPORTED_FORMATS: [&str; 8] = [
    "geojson",
    "shapefile",
    "kml",
    "kmz",
    "gpx",
    "gpkg",
    "csv",
    "wkt",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StylePreset {
    Input,
    Result,
}

impl StylePreset {
    pub fn style_for(self, geom_types: &[String]) -> LayerStyle {
        let shape_type = infer_shape_type(geom_types);
        match self {
            StylePreset::Input => LayerStyle {
                fill_color: "#38bdf8".into(),
                fill_opacity: 0.35,
                stroke_color: "#0ea5e9".into(),
                stroke_width: 2.0,
                stroke_opacity: 0.9,
                point_radius: 6.0,
                dash_array: None,
                shape_type: shape_type.into(),
                classification: None,
                label_field: None,
                blend_mode: None,
            },
            StylePreset::Result => LayerStyle {
                fill_color: "#34d399".into(),
                fill_opacity: 0.4,
                stroke_color: "#059669".into(),
                stroke_width: 2.0,
                stroke_opacity: 0.9,
                point_radius: 6.0,
                dash_array: None,
                shape_type: shape_type.into(),
                classification: None,
                label_field: None,
                blend_mode: None,
            },
        }
    }
}

pub fn infer_shape_type(geom_types: &[String]) -> &'static str {
    if geom_types
        .iter()
        .any(|g| g == "Polygon" || g == "MultiPolygon")
    {
        "polygon"
    } else if geom_types
        .iter()
        .any(|g| g == "LineString" || g == "MultiLineString")
    {
        "line"
    } else {
        "point"
    }
}

/// A persisted dataset together with the layer created for it.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct ImportOutcome {
    pub dataset: DatasetDetail,
    pub layer: Layer,
}

/// Ingest a spatial dataset, persist it and provision a styled map layer atomically.
pub async fn import_dataset(
    db: &AppDb,
    name: Option<String>,
    payload: &str,
    source_format: &str,
) -> AppResult<ImportOutcome> {
    let format = source_format.trim().to_ascii_lowercase();
    let owned_payload = payload.to_string();
    let owned_name = name.clone();

    let parsed = match format.as_str() {
        "gpkg" => {
            validate_payload_size(
                owned_payload.len(),
                MAX_BASE64_PAYLOAD_BYTES,
                "GeoPackage base64 payload",
            )
            .map_err(AppError::Validation)?;
            let bytes =
                tokio::task::spawn_blocking(move || decode_base64(&owned_payload)).await??;
            crate::gis::gpkg::parse_gpkg_bytes(&bytes)
                .await
                .map_err(AppError::Parse)?
        }
        "geojson" | "json" | "kml" | "gpx" | "csv" | "wkt" | "shapefile" | "kmz" => {
            let fmt_clone = format.clone();
            tokio::task::spawn_blocking(move || -> AppResult<ParsedGeoData> {
                match fmt_clone.as_str() {
                    "geojson" | "json" => parse_geojson_str(&owned_payload)
                        .map_err(|e| AppError::Parse(format!("invalid GeoJSON: {e}"))),
                    "kml" => {
                        crate::gis::kml::parse_kml_str(&owned_payload).map_err(AppError::Parse)
                    }
                    "gpx" => {
                        crate::gis::gpx::parse_gpx_str(&owned_payload).map_err(AppError::Parse)
                    }
                    "csv" => {
                        validate_payload_size(
                            owned_payload.len(),
                            MAX_IMPORT_PAYLOAD_BYTES,
                            "CSV payload",
                        )
                        .map_err(AppError::Validation)?;
                        let fc = csv_to_geojson(&owned_payload).map_err(AppError::Parse)?;
                        analyze_feature_collection(fc).map_err(AppError::Parse)
                    }
                    "wkt" => {
                        validate_payload_size(
                            owned_payload.len(),
                            MAX_IMPORT_PAYLOAD_BYTES,
                            "WKT payload",
                        )
                        .map_err(AppError::Validation)?;
                        let fc = wkt_to_geojson(&owned_payload).map_err(AppError::Parse)?;
                        analyze_feature_collection(fc).map_err(AppError::Parse)
                    }
                    "shapefile" => {
                        validate_payload_size(
                            owned_payload.len(),
                            MAX_BASE64_PAYLOAD_BYTES,
                            "Shapefile base64 payload",
                        )
                        .map_err(AppError::Validation)?;
                        let bytes = decode_base64(&owned_payload)?;
                        parse_shapefile_bytes(&bytes, owned_name)
                            .map_err(|e| AppError::Parse(format!("shapefile parsing failed: {e}")))
                    }
                    "kmz" => {
                        validate_payload_size(
                            owned_payload.len(),
                            MAX_BASE64_PAYLOAD_BYTES,
                            "KMZ base64 payload",
                        )
                        .map_err(AppError::Validation)?;
                        let bytes = decode_base64(&owned_payload)?;
                        crate::gis::kml::parse_kmz_bytes(&bytes).map_err(AppError::Parse)
                    }
                    _ => unreachable!(),
                }
            })
            .await??
        }
        other => {
            return Err(AppError::Parse(format!(
                "unsupported source format '{other}' (supported: {})",
                SUPPORTED_FORMATS.join(", ")
            )))
        }
    };

    persist_and_provision(db, parsed, name, &format, StylePreset::Input).await
}

/// Persist a geoprocessing output as a first-class dataset + result layer atomically.
pub async fn add_result_layer(
    db: &AppDb,
    layer_name: String,
    output_geojson: &str,
) -> AppResult<ImportOutcome> {
    let owned = output_geojson.to_string();
    let parsed = tokio::task::spawn_blocking(move || {
        parse_geojson_str(&owned)
            .map_err(|e| AppError::Analysis(format!("tool output rejected: {e}")))
    })
    .await??;

    persist_and_provision(db, parsed, Some(layer_name), "geojson", StylePreset::Result).await
}

/// Persist an already-parsed `ParsedGeoData` and provision a layer in one SQLite transaction.
pub async fn persist_and_provision(
    db: &AppDb,
    parsed: ParsedGeoData,
    name: Option<String>,
    format: &str,
    preset: StylePreset,
) -> AppResult<ImportOutcome> {
    if parsed.feature_count == 0 {
        return Err(AppError::Parse("dataset contains no features".into()));
    }

    let id = Uuid::new_v4().to_string();
    let display_name = name
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .unwrap_or_else(|| {
            format!(
                "{} {}",
                if format == "shapefile" {
                    "Shapefile"
                } else {
                    "Dataset"
                },
                &id[..6]
            )
        });

    let now = now_rfc3339();
    let fc = parsed.feature_collection;
    let geojson_str = tokio::task::spawn_blocking(move || serde_json::to_string(&fc)).await??;

    let dataset = DatasetDetail {
        id: id.clone(),
        name: display_name.clone(),
        format: format.to_string(),
        feature_count: parsed.feature_count,
        geom_types: parsed.geom_types.clone(),
        bbox: parsed.bbox,
        properties_schema: parsed.properties_schema,
        geojson: geojson_str,
        created_at: now.clone(),
        updated_at: now.clone(),
    };

    let z_index = db.next_layer_z_index().await?;
    let layer = Layer {
        id: Uuid::new_v4().to_string(),
        dataset_id: id,
        name: display_name,
        is_visible: true,
        opacity: 1.0,
        style: preset.style_for(&parsed.geom_types),
        z_index,
        created_at: now,
    };

    db.save_dataset_and_layer(&dataset, &layer).await?;
    Ok(ImportOutcome { dataset, layer })
}

pub fn decode_base64(payload: &str) -> AppResult<Vec<u8>> {
    use base64::Engine;
    Ok(base64::engine::general_purpose::STANDARD.decode(payload.trim())?)
}
