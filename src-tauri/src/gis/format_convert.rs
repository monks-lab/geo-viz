//! Hardened bidirectional geospatial format converter using RFC-compliant
//! `csv` and OGC `wkt` crates alongside KML, GPX, and GeoJSON.

use crate::gis::centroid::compute_geom_centroid;
use crate::gis::gpx::{geojson_to_gpx, parse_gpx_str};
use crate::gis::kml::{geojson_to_kml, parse_kml_str};
use crate::gis::parser::{geometry_type_name, parse_geojson_str};
use crate::gis::validate::{
    coord_xy, validate_payload_size, MAX_IMPORT_PAYLOAD_BYTES, MAX_RECURSION_DEPTH,
};
use crate::models::FormatConvertResult;
use geojson::{feature::Id, Feature, FeatureCollection, Geometry, Value as GeoValue};
use serde_json::{Map, Value as JsonValue};
use std::str::FromStr;

/// Unified bidirectional format conversion across `geojson`, `wkt`, `csv`, `kml`, `gpx`.
pub fn convert_format(
    input_format: &str,
    output_format: &str,
    content: &str,
) -> Result<FormatConvertResult, String> {
    validate_payload_size(content.len(), MAX_IMPORT_PAYLOAD_BYTES, "Conversion input")?;
    let in_fmt = normalize_format(input_format)?;
    let out_fmt = normalize_format(output_format)?;

    let mut warnings = Vec::new();

    let fc = match in_fmt {
        "geojson" => parse_geojson_str(content)?.feature_collection,
        "csv" => csv_to_geojson(content)?,
        "wkt" => wkt_to_geojson(content)?,
        "kml" => parse_kml_str(content)?.feature_collection,
        "gpx" => parse_gpx_str(content)?.feature_collection,
        other => return Err(format!("unsupported input format '{other}'")),
    };

    let feature_count = fc.features.len();

    let output = match out_fmt {
        "geojson" => serde_json::to_string_pretty(&fc).map_err(|e| e.to_string())?,
        "csv" => {
            if fc.features.iter().any(|f| {
                f.geometry
                    .as_ref()
                    .is_some_and(|g| !matches!(g.value, GeoValue::Point(_)))
            }) {
                warnings.push(
                    "Non-point geometries exported to CSV using true geometric centroids plus WKT column.".into(),
                );
            }
            geojson_to_csv(&fc)?
        }
        "wkt" => {
            if fc
                .features
                .iter()
                .any(|f| f.properties.as_ref().is_some_and(|p| !p.is_empty()))
            {
                warnings
                    .push("WKT stores geometries only; non-spatial attributes are omitted.".into());
            }
            geojson_to_wkt(&fc)?
        }
        "kml" => geojson_to_kml(&fc)?,
        "gpx" => geojson_to_gpx(&fc)?,
        other => return Err(format!("unsupported output format '{other}'")),
    };

    Ok(FormatConvertResult {
        output,
        feature_count,
        warnings,
    })
}

fn normalize_format(raw: &str) -> Result<&'static str, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "geojson" | "json" => Ok("geojson"),
        "csv" => Ok("csv"),
        "wkt" => Ok("wkt"),
        "kml" => Ok("kml"),
        "gpx" => Ok("gpx"),
        other => Err(format!(
            "unsupported format '{other}' (supported: geojson, wkt, csv, kml, gpx)"
        )),
    }
}

// ---------------------------------------------------------------------------
// 1. GeoJSON -> CSV (RFC 4180 via `csv::Writer`, true centroids + WKT column)
// ---------------------------------------------------------------------------

pub fn geojson_to_csv(fc: &FeatureCollection) -> Result<String, String> {
    let mut header_keys: Vec<String> = Vec::new();
    for f in &fc.features {
        if let Some(ref props) = f.properties {
            for k in props.keys() {
                if !header_keys.contains(k) {
                    header_keys.push(k.clone());
                }
            }
        }
    }
    header_keys.sort();

    let mut wtr = csv::WriterBuilder::new().from_writer(Vec::new());

    let mut headers = vec![
        "feature_id".to_string(),
        "geometry_type".to_string(),
        "centroid_lng".to_string(),
        "centroid_lat".to_string(),
        "wkt".to_string(),
    ];
    headers.extend(header_keys.clone());
    wtr.write_record(&headers).map_err(|e| e.to_string())?;

    for (idx, f) in fc.features.iter().enumerate() {
        let feat_id =
            f.id.as_ref()
                .map(|id| match id {
                    Id::String(s) => s.clone(),
                    Id::Number(n) => n.to_string(),
                })
                .unwrap_or_else(|| (idx + 1).to_string());

        let geom_type = f
            .geometry
            .as_ref()
            .map(|g| geometry_type_name(&g.value))
            .unwrap_or("None");

        let (c_lng, c_lat) = f
            .geometry
            .as_ref()
            .and_then(compute_geom_centroid)
            .map(|c| (c[0].to_string(), c[1].to_string()))
            .unwrap_or_else(|| (String::new(), String::new()));

        let wkt_col = f
            .geometry
            .as_ref()
            .map(|g| geom_to_wkt_str(&g.value))
            .unwrap_or_default();

        let mut row = Vec::with_capacity(5 + header_keys.len());
        row.push(feat_id);
        row.push(geom_type.to_string());
        row.push(c_lng);
        row.push(c_lat);
        row.push(wkt_col);

        let props = f.properties.as_ref();
        for k in &header_keys {
            let val_str = props
                .and_then(|p| p.get(k))
                .map(|v| match v {
                    JsonValue::String(s) => s.clone(),
                    JsonValue::Number(n) => n.to_string(),
                    JsonValue::Bool(b) => b.to_string(),
                    JsonValue::Null => String::new(),
                    other => other.to_string(),
                })
                .unwrap_or_default();
            row.push(val_str);
        }

        wtr.write_record(&row).map_err(|e| e.to_string())?;
    }

    let bytes = wtr.into_inner().map_err(|e| e.to_string())?;
    let text = String::from_utf8(bytes).map_err(|e| e.to_string())?;
    Ok(text.trim_end_matches(['\r', '\n']).to_string())
}

// ---------------------------------------------------------------------------
// 2. GeoJSON -> WKT (panic-free, supports all 7 OGC geometry types + EMPTY)
// ---------------------------------------------------------------------------

pub fn geojson_to_wkt(fc: &FeatureCollection) -> Result<String, String> {
    let mut wkt_lines = Vec::new();
    for f in &fc.features {
        if let Some(ref geom) = f.geometry {
            let wkt_str = geom_to_wkt_str(&geom.value);
            if !wkt_str.is_empty() {
                wkt_lines.push(wkt_str);
            }
        }
    }
    if wkt_lines.is_empty() {
        return Err("No valid vector geometries found in GeoJSON".to_string());
    }
    Ok(wkt_lines.join("\n"))
}

pub fn geom_to_wkt_str(val: &GeoValue) -> String {
    geom_to_wkt_inner(val, 0)
}

fn geom_to_wkt_inner(val: &GeoValue, depth: usize) -> String {
    if depth > MAX_RECURSION_DEPTH {
        return String::new();
    }
    match val {
        GeoValue::Point(c) => match coord_xy(c) {
            Some((x, y)) => format!("POINT({x} {y})"),
            None => "POINT EMPTY".to_string(),
        },
        GeoValue::MultiPoint(pts) => {
            let valid: Vec<String> = pts
                .iter()
                .filter_map(|c| coord_xy(c).map(|(x, y)| format!("{x} {y}")))
                .collect();
            if valid.is_empty() {
                "MULTIPOINT EMPTY".to_string()
            } else {
                format!("MULTIPOINT({})", valid.join(", "))
            }
        }
        GeoValue::LineString(pts) => {
            let valid = format_wkt_coords(pts);
            if valid.is_empty() {
                "LINESTRING EMPTY".to_string()
            } else {
                format!("LINESTRING({valid})")
            }
        }
        GeoValue::MultiLineString(lines) => {
            let parts: Vec<String> = lines
                .iter()
                .map(|l| format_wkt_coords(l))
                .filter(|s| !s.is_empty())
                .map(|s| format!("({s})"))
                .collect();
            if parts.is_empty() {
                "MULTILINESTRING EMPTY".to_string()
            } else {
                format!("MULTILINESTRING({})", parts.join(", "))
            }
        }
        GeoValue::Polygon(rings) => {
            let parts: Vec<String> = rings
                .iter()
                .map(|r| format_wkt_coords(r))
                .filter(|s| !s.is_empty())
                .map(|s| format!("({s})"))
                .collect();
            if parts.is_empty() {
                "POLYGON EMPTY".to_string()
            } else {
                format!("POLYGON({})", parts.join(", "))
            }
        }
        GeoValue::MultiPolygon(polys) => {
            let parts: Vec<String> = polys
                .iter()
                .filter_map(|poly| {
                    let rings: Vec<String> = poly
                        .iter()
                        .map(|r| format_wkt_coords(r))
                        .filter(|s| !s.is_empty())
                        .map(|s| format!("({s})"))
                        .collect();
                    (!rings.is_empty()).then(|| format!("({})", rings.join(", ")))
                })
                .collect();
            if parts.is_empty() {
                "MULTIPOLYGON EMPTY".to_string()
            } else {
                format!("MULTIPOLYGON({})", parts.join(", "))
            }
        }
        GeoValue::GeometryCollection(geoms) => {
            let parts: Vec<String> = geoms
                .iter()
                .map(|g| geom_to_wkt_inner(&g.value, depth + 1))
                .filter(|s| !s.is_empty())
                .collect();
            if parts.is_empty() {
                "GEOMETRYCOLLECTION EMPTY".to_string()
            } else {
                format!("GEOMETRYCOLLECTION({})", parts.join(", "))
            }
        }
    }
}

fn format_wkt_coords(pts: &[Vec<f64>]) -> String {
    pts.iter()
        .filter_map(|c| coord_xy(c).map(|(x, y)| format!("{x} {y}")))
        .collect::<Vec<_>>()
        .join(", ")
}

// ---------------------------------------------------------------------------
// 3. CSV -> GeoJSON (RFC 4180 via `csv::Reader`, supports WKT or Lat/Lng)
// ---------------------------------------------------------------------------

pub fn csv_to_geojson(csv_text: &str) -> Result<FeatureCollection, String> {
    let cleaned = csv_text.trim_start_matches('\u{feff}');
    if cleaned.trim().is_empty() {
        return Err("CSV is empty".to_string());
    }

    let mut rdr = csv::ReaderBuilder::new()
        .flexible(true)
        .trim(csv::Trim::Headers)
        .from_reader(cleaned.as_bytes());

    let headers: Vec<String> = rdr
        .headers()
        .map_err(|e| format!("Failed to read CSV headers: {e}"))?
        .iter()
        .map(|s| s.trim().to_string())
        .collect();

    if headers.is_empty() {
        return Err("CSV header row is empty".to_string());
    }

    let mut lat_idx = None;
    let mut lng_idx = None;
    let mut wkt_idx = None;

    for (i, h) in headers.iter().enumerate() {
        match h.to_ascii_lowercase().as_str() {
            "lat" | "latitude" | "y" | "centroid_lat" => lat_idx = Some(i),
            "lng" | "lon" | "long" | "longitude" | "x" | "centroid_lng" => lng_idx = Some(i),
            "wkt" | "geometry" | "geom" => wkt_idx = Some(i),
            _ => {}
        }
    }

    if wkt_idx.is_none() && (lat_idx.is_none() || lng_idx.is_none()) {
        return Err(
            "Could not find WKT or Latitude/Longitude (lat/lng, y/x) columns in CSV".to_string(),
        );
    }

    let mut features = Vec::new();
    for (row_idx, record_res) in rdr.records().enumerate() {
        let record =
            record_res.map_err(|e| format!("CSV parse error at row {}: {e}", row_idx + 2))?;

        let geometry = wkt_idx
            .and_then(|wi| record.get(wi))
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .and_then(|w| parse_single_wkt_geom(w).ok())
            .or_else(|| {
                let lat: f64 = record.get(lat_idx?)?.trim().parse().ok()?;
                let lng: f64 = record.get(lng_idx?)?.trim().parse().ok()?;
                if lat.is_finite() && lng.is_finite() {
                    Some(GeoValue::Point(vec![lng, lat]))
                } else {
                    None
                }
            });

        let Some(geom_val) = geometry else {
            continue;
        };

        let mut props = Map::new();
        for (i, h) in headers.iter().enumerate() {
            if Some(i) == wkt_idx {
                continue;
            }
            if let Some(raw) = record.get(i) {
                let trimmed = raw.trim();
                let val = if let Ok(n) = trimmed.parse::<i64>() {
                    JsonValue::from(n)
                } else if let Ok(f) = trimmed.parse::<f64>() {
                    if f.is_finite() {
                        JsonValue::from(f)
                    } else {
                        JsonValue::String(trimmed.to_string())
                    }
                } else {
                    JsonValue::String(trimmed.to_string())
                };
                props.insert(h.clone(), val);
            }
        }

        features.push(Feature {
            bbox: None,
            geometry: Some(Geometry::new(geom_val)),
            id: Some(Id::Number(serde_json::Number::from(row_idx + 1))),
            properties: Some(props),
            foreign_members: None,
        });
    }

    if features.is_empty() {
        return Err("No valid coordinate or WKT rows found in CSV".to_string());
    }

    Ok(FeatureCollection {
        bbox: None,
        features,
        foreign_members: None,
    })
}

pub fn csv_to_wkt(csv_text: &str) -> Result<String, String> {
    let fc = csv_to_geojson(csv_text)?;
    geojson_to_wkt(&fc)
}

// ---------------------------------------------------------------------------
// 5. WKT -> GeoJSON (OGC-compliant via `wkt` crate)
// ---------------------------------------------------------------------------

pub fn wkt_to_geojson(wkt_text: &str) -> Result<FeatureCollection, String> {
    let mut features = Vec::new();
    let mut feat_idx = 1usize;

    for line in wkt_text.lines() {
        let trimmed = line.trim();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }

        let geom_val = parse_single_wkt_geom(trimmed)?;
        let mut props = Map::new();
        props.insert("feature_id".to_string(), serde_json::json!(feat_idx));
        props.insert("wkt_source".to_string(), serde_json::json!(trimmed));

        features.push(Feature {
            bbox: None,
            geometry: Some(Geometry::new(geom_val)),
            id: Some(Id::Number(serde_json::Number::from(feat_idx))),
            properties: Some(props),
            foreign_members: None,
        });

        feat_idx += 1;
    }

    if features.is_empty() {
        return Err("No valid WKT geometries could be parsed".to_string());
    }

    Ok(FeatureCollection {
        bbox: None,
        features,
        foreign_members: None,
    })
}

pub fn wkt_to_csv(wkt_text: &str) -> Result<String, String> {
    let fc = wkt_to_geojson(wkt_text)?;
    geojson_to_csv(&fc)
}

fn parse_single_wkt_geom(raw: &str) -> Result<GeoValue, String> {
    let parsed = wkt::Wkt::<f64>::from_str(raw).map_err(|e| format!("Invalid WKT: {e}"))?;
    wkt_to_geojson_value(&parsed, 0)
}

fn wkt_coord(c: &wkt::types::Coord<f64>) -> Result<Vec<f64>, String> {
    if !c.x.is_finite() || !c.y.is_finite() {
        return Err("WKT contains non-finite coordinates".into());
    }
    Ok(vec![c.x, c.y])
}

fn wkt_to_geojson_value(geom: &wkt::Wkt<f64>, depth: usize) -> Result<GeoValue, String> {
    if depth > MAX_RECURSION_DEPTH {
        return Err("WKT GeometryCollection nesting exceeds maximum depth".into());
    }
    match geom {
        wkt::Wkt::Point(p) => {
            let c = p.coord().ok_or("Empty POINT geometry in WKT")?;
            Ok(GeoValue::Point(wkt_coord(c)?))
        }
        wkt::Wkt::LineString(ls) => {
            let pts: Result<Vec<Vec<f64>>, String> = ls.coords().iter().map(wkt_coord).collect();
            let pts = pts?;
            if pts.len() < 2 {
                return Err("WKT LINESTRING must have at least 2 points".into());
            }
            Ok(GeoValue::LineString(pts))
        }
        wkt::Wkt::Polygon(poly) => {
            let mut rings = Vec::new();
            for ring in poly.rings() {
                let pts: Result<Vec<Vec<f64>>, String> =
                    ring.coords().iter().map(wkt_coord).collect();
                let pts = pts?;
                if pts.len() >= 3 {
                    rings.push(pts);
                }
            }
            if rings.is_empty() {
                return Err("Empty POLYGON geometry in WKT".into());
            }
            Ok(GeoValue::Polygon(rings))
        }
        wkt::Wkt::MultiPoint(mp) => {
            let pts: Result<Vec<Vec<f64>>, String> = mp
                .points()
                .iter()
                .filter_map(|p| p.coord())
                .map(wkt_coord)
                .collect();
            Ok(GeoValue::MultiPoint(pts?))
        }
        wkt::Wkt::MultiLineString(mls) => {
            let mut lines = Vec::new();
            for ls in mls.line_strings() {
                let pts: Result<Vec<Vec<f64>>, String> =
                    ls.coords().iter().map(wkt_coord).collect();
                let pts = pts?;
                if !pts.is_empty() {
                    lines.push(pts);
                }
            }
            Ok(GeoValue::MultiLineString(lines))
        }
        wkt::Wkt::MultiPolygon(mp) => {
            let mut polys = Vec::new();
            for poly in mp.polygons() {
                let mut rings = Vec::new();
                for ring in poly.rings() {
                    let pts: Result<Vec<Vec<f64>>, String> =
                        ring.coords().iter().map(wkt_coord).collect();
                    let pts = pts?;
                    if pts.len() >= 3 {
                        rings.push(pts);
                    }
                }
                if !rings.is_empty() {
                    polys.push(rings);
                }
            }
            Ok(GeoValue::MultiPolygon(polys))
        }
        wkt::Wkt::GeometryCollection(gc) => {
            let mut geoms = Vec::new();
            for g in gc.geometries() {
                geoms.push(Geometry::new(wkt_to_geojson_value(g, depth + 1)?));
            }
            Ok(GeoValue::GeometryCollection(geoms))
        }
    }
}
