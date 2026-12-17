//! Hardened GeoPackage (`.gpkg`) ingestion.
//!
//! Opens untrusted GeoPackage SQLite archives read-only in an auto-cleaned
//! `tempfile::TempDir`, rejects malicious SQLite views, enforces query timeouts,
//! and safely decodes GPKG + ISO/EWKB binary geometries (including SRID flag
//! `0x2000_0000` and recursion depth limits).

use super::parser::{analyze_feature_collection, ParsedGeoData};
use super::validate::{
    validate_payload_size, MAX_FEATURES, MAX_IMPORT_PAYLOAD_BYTES, MAX_RECURSION_DEPTH,
};
use geojson::{Feature, FeatureCollection, Geometry, Value as GeoValue};
use serde_json::{Map, Value as JsonValue};
use sqlx::sqlite::{SqliteConnectOptions, SqlitePoolOptions, SqliteRow};
use sqlx::{Column, Row, TypeInfo, ValueRef};
use std::time::Duration;

pub async fn parse_gpkg_bytes(bytes: &[u8]) -> Result<ParsedGeoData, String> {
    validate_payload_size(bytes.len(), MAX_IMPORT_PAYLOAD_BYTES, "GeoPackage payload")?;
    if bytes.len() < 16 || &bytes[0..16] != b"SQLite format 3\0" {
        return Err("file does not have a valid SQLite / GeoPackage header".into());
    }

    // Stage into a TempDir on the blocking pool so async workers never block on disk I/O.
    // `TempDir` automatically removes itself on drop (including panics and cancellations).
    let owned = bytes.to_vec();
    let (temp_dir, db_path) = tokio::task::spawn_blocking(move || -> Result<_, String> {
        let dir = tempfile::Builder::new()
            .prefix("geoviz_gpkg_")
            .tempdir()
            .map_err(|e| format!("failed to allocate temp dir: {e}"))?;
        let path = dir.path().join("data.gpkg");
        std::fs::write(&path, &owned).map_err(|e| format!("failed to stage GeoPackage: {e}"))?;
        Ok((dir, path))
    })
    .await
    .map_err(|_| "GeoPackage staging task failed".to_string())??;

    let result = read_gpkg_feature_table(&db_path).await;
    drop(temp_dir);
    result
}

async fn read_gpkg_feature_table(db_path: &std::path::Path) -> Result<ParsedGeoData, String> {
    let options = SqliteConnectOptions::new()
        .filename(db_path)
        .read_only(true)
        .pragma("query_only", "ON")
        .busy_timeout(Duration::from_secs(5));

    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .acquire_timeout(Duration::from_secs(5))
        .connect_with(options)
        .await
        .map_err(|e| format!("cannot open GeoPackage (not valid SQLite?): {e}"))?;

    // Security: JOIN against sqlite_master WHERE type = 'table' to reject malicious
    // SQLite VIEWs (which could embed infinite recursive CTE bombs).
    let tables: Vec<(String, String)> = tokio::time::timeout(
        Duration::from_secs(10),
        sqlx::query_as(
            r#"
            SELECT c.table_name AS t, g.column_name AS gcol
            FROM gpkg_contents c
            JOIN gpkg_geometry_columns g ON g.table_name = c.table_name
            JOIN sqlite_master m ON m.name = c.table_name AND m.type = 'table'
            WHERE c.data_type = 'features'
            ORDER BY c.table_name
            "#,
        )
        .fetch_all(&pool),
    )
    .await
    .map_err(|_| "GeoPackage metadata query timed out".to_string())?
    .map_err(|e| format!("not a valid GeoPackage (missing metadata tables): {e}"))?;

    let (table, geom_col) = tables
        .first()
        .cloned()
        .ok_or("GeoPackage contains no feature tables")?;

    if table.contains('\0') {
        pool.close().await;
        return Err("GeoPackage table name contains invalid null byte".into());
    }

    let query_str = format!(
        r#"SELECT * FROM "{}" LIMIT {}"#,
        table.replace('"', "\"\""),
        MAX_FEATURES
    );
    let rows = tokio::time::timeout(
        Duration::from_secs(10),
        sqlx::query(sqlx::AssertSqlSafe(query_str)).fetch_all(&pool),
    )
    .await
    .map_err(|_| "GeoPackage feature query timed out".to_string())?
    .map_err(|e| format!("failed to read feature table '{table}': {e}"))?;

    let mut features = Vec::with_capacity(rows.len());
    for row in &rows {
        if let Some(f) = row_to_feature(row, &geom_col) {
            features.push(f);
        }
    }
    pool.close().await;

    if features.is_empty() {
        return Err("GeoPackage feature table contains no readable geometries".into());
    }

    analyze_feature_collection(FeatureCollection {
        bbox: None,
        features,
        foreign_members: None,
    })
}

fn row_to_feature(row: &SqliteRow, geom_col: &str) -> Option<Feature> {
    let mut properties = Map::new();
    let mut geometry: Option<Geometry> = None;

    for (i, col) in row.columns().iter().enumerate() {
        let name = col.name();
        if name == geom_col {
            let blob: Option<Vec<u8>> = row.try_get(i).ok();
            if let Some(blob) = blob {
                geometry = decode_gpkg_blob(&blob).map(Geometry::new).ok();
            }
            continue;
        }
        if let Ok(raw) = row.try_get_raw(i) {
            if raw.is_null() {
                continue;
            }
        }
        match col.type_info().name() {
            "INTEGER" => {
                if let Ok(v) = row.try_get::<i64, _>(i) {
                    properties.insert(name.to_string(), JsonValue::from(v));
                }
            }
            "REAL" => {
                if let Ok(v) = row.try_get::<f64, _>(i) {
                    if v.is_finite() {
                        properties.insert(name.to_string(), JsonValue::from(v));
                    }
                }
            }
            "BOOLEAN" => {
                if let Ok(v) = row.try_get::<bool, _>(i) {
                    properties.insert(name.to_string(), JsonValue::Bool(v));
                }
            }
            "TEXT" => {
                if let Ok(v) = row.try_get::<String, _>(i) {
                    properties.insert(name.to_string(), JsonValue::String(v));
                }
            }
            _ => {
                if let Ok(v) = row.try_get::<i64, _>(i) {
                    properties.insert(name.to_string(), JsonValue::from(v));
                } else if let Ok(v) = row.try_get::<f64, _>(i) {
                    if v.is_finite() {
                        properties.insert(name.to_string(), JsonValue::from(v));
                    }
                } else if let Ok(v) = row.try_get::<String, _>(i) {
                    properties.insert(name.to_string(), JsonValue::String(v));
                }
            }
        }
    }

    // Require a decoded geometry so corrupted blobs do not pollute the dataset.
    let geometry = geometry?;
    Some(Feature {
        bbox: None,
        geometry: Some(geometry),
        id: None,
        properties: Some(properties),
        foreign_members: None,
    })
}

// ---------------------------------------------------------------------------
// GPKG binary geometry decoding (hardened against recursion & EWKB SRID shift)
// ---------------------------------------------------------------------------

/// Decode a GeoPackage geometry blob: `"GP"` header + envelope + standard WKB.
pub fn decode_gpkg_blob(blob: &[u8]) -> Result<GeoValue, String> {
    if blob.len() < 8 || &blob[0..2] != b"GP" {
        return Err("geometry blob lacks GPKG magic header".into());
    }
    let version = blob[2];
    if version != 0 {
        return Err(format!("unsupported GPKG geometry version {version}"));
    }
    let flags = blob[3];
    if flags & 0x20 != 0 {
        return Err("extended GPKG geometry headers are not supported".into());
    }

    let envelope_code = (flags >> 1) & 0x07;
    let envelope_doubles = match envelope_code {
        0 => 0usize,
        1 => 4,
        2 | 3 => 6,
        4 => 8,
        other => return Err(format!("reserved envelope code {other}")),
    };
    let empty = flags & 0x10 != 0;

    let wkb_offset = 8usize
        .checked_add(envelope_doubles * 8)
        .ok_or("GPKG envelope offset overflow")?;
    if blob.len() < wkb_offset {
        return Err("truncated GPKG geometry header".into());
    }
    if empty {
        return Err("empty geometry".into());
    }

    decode_wkb(&blob[wkb_offset..])
}

/// Decode one standard WKB/EWKB geometry with strict recursion and bounds checks.
pub fn decode_wkb(data: &[u8]) -> Result<GeoValue, String> {
    let mut pos = 0usize;
    decode_wkb_inner(data, &mut pos, 0)
}

fn decode_wkb_inner(data: &[u8], pos: &mut usize, depth: usize) -> Result<GeoValue, String> {
    if depth > MAX_RECURSION_DEPTH {
        return Err(format!(
            "WKB geometry nesting exceeds maximum depth of {MAX_RECURSION_DEPTH}"
        ));
    }
    if data.len().saturating_sub(*pos) < 5 {
        return Err("truncated WKB header".into());
    }
    let little_endian = match data[*pos] {
        0 => false,
        1 => true,
        b => return Err(format!("invalid WKB byte-order byte {b}")),
    };
    *pos += 1;

    let rd_u32 = |data: &[u8], pos: &mut usize| -> Result<u64, String> {
        if data.len().saturating_sub(*pos) < 4 {
            return Err("truncated WKB integer".into());
        }
        let bytes = [data[*pos], data[*pos + 1], data[*pos + 2], data[*pos + 3]];
        *pos += 4;
        Ok(if little_endian {
            u32::from_le_bytes(bytes) as u64
        } else {
            u32::from_be_bytes(bytes) as u64
        })
    };

    let raw_type = rd_u32(data, pos)?;

    let mut has_z = false;
    let mut has_m = false;
    let mut has_srid = false;
    let base_type: u64;

    if (3000..4000).contains(&raw_type) {
        has_z = true;
        has_m = true;
        base_type = raw_type - 3000;
    } else if (2000..3000).contains(&raw_type) {
        has_m = true;
        base_type = raw_type - 2000;
    } else if (1000..2000).contains(&raw_type) {
        has_z = true;
        base_type = raw_type - 1000;
    } else {
        if raw_type & 0x8000_0000 != 0 {
            has_z = true;
        }
        if raw_type & 0x4000_0000 != 0 {
            has_m = true;
        }
        if raw_type & 0x2000_0000 != 0 {
            has_srid = true;
        }
        base_type = raw_type & 0xFF;
    }

    // EWKB embeds a 4-byte SRID integer right after the geometry type when bit 0x2000_0000 is set.
    if has_srid {
        let _srid = rd_u32(data, pos)?;
    }

    let dims = 2 + usize::from(has_z) + usize::from(has_m);

    fn coord(data: &[u8], pos: &mut usize, dims: usize, le: bool) -> Result<Vec<f64>, String> {
        let needed = dims.checked_mul(8).ok_or("WKB coordinate size overflow")?;
        if data.len().saturating_sub(*pos) < needed {
            return Err("truncated WKB coordinate".into());
        }
        let mut out = Vec::with_capacity(2);
        for d in 0..dims {
            let bytes = [
                data[*pos],
                data[*pos + 1],
                data[*pos + 2],
                data[*pos + 3],
                data[*pos + 4],
                data[*pos + 5],
                data[*pos + 6],
                data[*pos + 7],
            ];
            *pos += 8;
            let v = if le {
                f64::from_le_bytes(bytes)
            } else {
                f64::from_be_bytes(bytes)
            };
            if d < 2 {
                if !v.is_finite() {
                    return Err("WKB coordinate contains non-finite value".into());
                }
                out.push(v);
            }
        }
        Ok(out)
    }

    match base_type {
        1 => Ok(GeoValue::Point(coord(data, pos, dims, little_endian)?)),
        2 => {
            let n = rd_u32(data, pos)? as usize;
            let max_possible = data.len().saturating_sub(*pos) / (dims * 8);
            if n > max_possible {
                return Err("WKB LineString point count exceeds remaining bytes".into());
            }
            let mut pts = Vec::with_capacity(n.min(4096));
            for _ in 0..n {
                pts.push(coord(data, pos, dims, little_endian)?);
            }
            Ok(GeoValue::LineString(pts))
        }
        3 => {
            let ring_count = rd_u32(data, pos)? as usize;
            let max_rings = data.len().saturating_sub(*pos) / 4;
            if ring_count > max_rings {
                return Err("WKB Polygon ring count exceeds remaining bytes".into());
            }
            let mut rings = Vec::with_capacity(ring_count.min(1024));
            for _ in 0..ring_count {
                let n = rd_u32(data, pos)? as usize;
                let max_pts = data.len().saturating_sub(*pos) / (dims * 8);
                if n > max_pts {
                    return Err("WKB Polygon ring vertex count exceeds remaining bytes".into());
                }
                let mut ring = Vec::with_capacity(n.min(4096));
                for _ in 0..n {
                    ring.push(coord(data, pos, dims, little_endian)?);
                }
                rings.push(ring);
            }
            Ok(GeoValue::Polygon(rings))
        }
        4..=7 => {
            let n = rd_u32(data, pos)? as usize;
            let max_parts = data.len().saturating_sub(*pos) / 5;
            if n > max_parts {
                return Err("WKB multi-geometry part count exceeds remaining bytes".into());
            }
            let mut parts = Vec::with_capacity(n.min(4096));
            for _ in 0..n {
                parts.push(decode_wkb_inner(data, pos, depth + 1)?);
            }
            match base_type {
                4 => Ok(GeoValue::MultiPoint(
                    parts
                        .into_iter()
                        .filter_map(|g| match g {
                            GeoValue::Point(c) => Some(c),
                            _ => None,
                        })
                        .collect(),
                )),
                5 => Ok(GeoValue::MultiLineString(
                    parts.into_iter().filter_map(to_lines).collect(),
                )),
                6 => Ok(GeoValue::MultiPolygon(
                    parts.into_iter().filter_map(to_polys).collect(),
                )),
                _ => Ok(GeoValue::GeometryCollection(
                    parts.into_iter().map(geojson::Geometry::new).collect(),
                )),
            }
        }
        other => Err(format!("unsupported WKB geometry type {other}")),
    }
}

fn to_lines(g: GeoValue) -> Option<Vec<Vec<f64>>> {
    match g {
        GeoValue::LineString(l) => Some(l),
        _ => None,
    }
}

fn to_polys(g: GeoValue) -> Option<Vec<Vec<Vec<f64>>>> {
    match g {
        GeoValue::Polygon(p) => Some(p),
        _ => None,
    }
}
