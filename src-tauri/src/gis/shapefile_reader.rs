//! Hardened ESRI Shapefile (`.shp` / `.zip`) reader with ZIP-bomb guards,
//! proper MultiPolygon outer/inner ring classification, full DBF type support,
//! and record-level fault tolerance.

use crate::gis::parser::{analyze_feature_collection, ParsedGeoData};
use crate::gis::validate::{
    ensure_ring_closed, read_bounded, validate_payload_size, MAX_DECOMPRESSED_BYTES,
    MAX_IMPORT_PAYLOAD_BYTES, MAX_ZIP_ENTRIES,
};
use geo::{Contains, Coord, LineString as GeoLine, Point as GeoPoint, Polygon as GeoPoly};
use geojson::{Feature, FeatureCollection, Geometry, Value};
use serde_json::{json, Map};
use shapefile::dbase;
use std::io::Cursor;

pub fn parse_shapefile_bytes(
    shp_or_zip_bytes: &[u8],
    _layer_name: Option<String>,
) -> Result<ParsedGeoData, String> {
    validate_payload_size(
        shp_or_zip_bytes.len(),
        MAX_IMPORT_PAYLOAD_BYTES,
        "Shapefile payload",
    )?;
    if shp_or_zip_bytes.is_empty() {
        return Err("Shapefile buffer is empty".to_string());
    }

    // Check ZIP magic bytes (PK\x03\x04, PK\x05\x06, PK\x07\x08)
    if shp_or_zip_bytes.len() >= 4
        && (shp_or_zip_bytes[0..4] == [0x50, 0x4B, 0x03, 0x04]
            || shp_or_zip_bytes[0..4] == [0x50, 0x4B, 0x05, 0x06]
            || shp_or_zip_bytes[0..4] == [0x50, 0x4B, 0x07, 0x08])
    {
        parse_shapefile_zip(shp_or_zip_bytes)
    } else {
        parse_raw_shp_bytes(shp_or_zip_bytes, None)
    }
}

pub fn parse_shapefile_zip(zip_bytes: &[u8]) -> Result<ParsedGeoData, String> {
    let cursor = Cursor::new(zip_bytes);
    let mut archive =
        zip::ZipArchive::new(cursor).map_err(|e| format!("Invalid ZIP archive: {e}"))?;

    if archive.len() > MAX_ZIP_ENTRIES {
        return Err(format!(
            "ZIP archive contains {} entries (maximum {MAX_ZIP_ENTRIES})",
            archive.len()
        ));
    }

    let mut shp_entry: Option<(String, Vec<u8>)> = None;
    let mut dbf_entries: Vec<(String, Vec<u8>)> = Vec::new();

    for i in 0..archive.len() {
        let file = archive.by_index(i).map_err(|e| e.to_string())?;
        if file.is_dir() {
            continue;
        }
        let name = file
            .name()
            .map_err(|e| format!("invalid ZIP entry name: {e}"))?
            .into_owned();
        let lower = name.to_lowercase();

        // Skip macOS metadata and hidden files across both POSIX & Windows separators.
        if lower.contains("__macosx")
            || lower.starts_with('.')
            || lower.contains("/.")
            || lower.contains("\\.")
        {
            continue;
        }

        if lower.ends_with(".shp") && shp_entry.is_none() {
            let buf = read_bounded(file, MAX_DECOMPRESSED_BYTES, &name)?;
            shp_entry = Some((stem_lower(&lower), buf));
        } else if lower.ends_with(".dbf") {
            let buf = read_bounded(file, MAX_DECOMPRESSED_BYTES, &name)?;
            dbf_entries.push((stem_lower(&lower), buf));
        }
    }

    let (shp_stem, shp_data) =
        shp_entry.ok_or_else(|| "ZIP archive does not contain a valid .shp file".to_string())?;

    // Match the .dbf whose stem matches the .shp (falling back to sole .dbf if unique).
    let dbf_data = dbf_entries
        .iter()
        .find(|(s, _)| *s == shp_stem)
        .or_else(|| {
            if dbf_entries.len() == 1 {
                dbf_entries.first()
            } else {
                None
            }
        })
        .map(|(_, b)| b.as_slice());

    parse_raw_shp_bytes(&shp_data, dbf_data)
}

fn stem_lower(path_lower: &str) -> String {
    let fname = path_lower.rsplit(['/', '\\']).next().unwrap_or(path_lower);
    fname
        .rsplit_once('.')
        .map(|(stem, _)| stem.to_string())
        .unwrap_or_else(|| fname.to_string())
}

pub fn parse_raw_shp_bytes(
    shp_bytes: &[u8],
    dbf_bytes: Option<&[u8]>,
) -> Result<ParsedGeoData, String> {
    let mut shape_reader = shapefile::ShapeReader::new(Cursor::new(shp_bytes))
        .map_err(|e| format!("Failed to read Shapefile: {e}"))?;

    // Collect DBF records tolerantly so a single corrupt record never drops the whole table.
    let mut dbf_records: Vec<Option<dbase::Record>> = Vec::new();
    if let Some(dbf_data) = dbf_bytes {
        if let Ok(mut dbase_reader) = dbase::Reader::new(Cursor::new(dbf_data)) {
            for rec in dbase_reader.iter_records() {
                match rec {
                    Ok(r) => dbf_records.push(Some(r)),
                    Err(e) => {
                        tracing::warn!(error = %e, "Skipping malformed DBF attribute record");
                        dbf_records.push(None);
                    }
                }
            }
        }
    }

    let mut features: Vec<Feature> = Vec::new();

    for (idx, shape_res) in shape_reader.iter_shapes().enumerate() {
        let Ok(shape) = shape_res else {
            continue;
        };
        let Ok(geojson_geom) = shape_to_geojson_geometry(shape) else {
            continue;
        };

        let mut props_map = Map::new();
        if let Some(record) = dbf_records.get_mut(idx).and_then(Option::take) {
            for (key, field_value) in record {
                props_map.insert(key, dbase_field_to_json(field_value));
            }
        }

        features.push(Feature {
            bbox: None,
            geometry: Some(geojson_geom),
            id: None,
            properties: Some(props_map),
            foreign_members: None,
        });
    }

    if features.is_empty() {
        return Err("Shapefile contains no readable features or valid geometry".to_string());
    }

    analyze_feature_collection(FeatureCollection {
        bbox: None,
        features,
        foreign_members: None,
    })
}

fn dbase_field_to_json(field_value: dbase::FieldValue) -> serde_json::Value {
    match field_value {
        dbase::FieldValue::Character(Some(s)) => json!(s.trim()),
        dbase::FieldValue::Numeric(Some(n)) if n.is_finite() => json!(n),
        dbase::FieldValue::Float(Some(f)) if f.is_finite() => json!(f as f64),
        dbase::FieldValue::Double(d) if d.is_finite() => json!(d),
        dbase::FieldValue::Integer(i) => json!(i),
        dbase::FieldValue::Currency(c) if c.is_finite() => json!(c),
        dbase::FieldValue::Logical(Some(b)) => json!(b),
        dbase::FieldValue::Date(Some(d)) => {
            json!(format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day()))
        }
        dbase::FieldValue::DateTime(dt) => {
            let d = dt.date();
            let t = dt.time();
            json!(format!(
                "{:04}-{:02}-{:02}T{:02}:{:02}:{:02}Z",
                d.year(),
                d.month(),
                d.day(),
                t.hours(),
                t.minutes(),
                t.seconds()
            ))
        }
        dbase::FieldValue::Memo(m) => json!(m.trim()),
        _ => json!(null),
    }
}

fn shape_to_geojson_geometry(shape: shapefile::Shape) -> Result<Geometry, String> {
    match shape {
        shapefile::Shape::Point(pt) => Ok(Geometry::new(Value::Point(vec![pt.x, pt.y]))),
        shapefile::Shape::PointM(pt) => Ok(Geometry::new(Value::Point(vec![pt.x, pt.y]))),
        shapefile::Shape::PointZ(pt) => Ok(Geometry::new(Value::Point(vec![pt.x, pt.y, pt.z]))),
        shapefile::Shape::Polyline(poly) => polyline_parts(
            poly.parts()
                .iter()
                .map(|part| part.iter().map(|p| vec![p.x, p.y]).collect())
                .collect(),
        ),
        shapefile::Shape::PolylineM(poly) => polyline_parts(
            poly.parts()
                .iter()
                .map(|part| part.iter().map(|p| vec![p.x, p.y]).collect())
                .collect(),
        ),
        shapefile::Shape::PolylineZ(poly) => polyline_parts(
            poly.parts()
                .iter()
                .map(|part| part.iter().map(|p| vec![p.x, p.y, p.z]).collect())
                .collect(),
        ),
        shapefile::Shape::Polygon(poly) => classify_shapefile_rings(
            poly.rings()
                .iter()
                .map(|r| match r {
                    shapefile::PolygonRing::Outer(pts) => {
                        (true, pts.iter().map(|p| vec![p.x, p.y]).collect())
                    }
                    shapefile::PolygonRing::Inner(pts) => {
                        (false, pts.iter().map(|p| vec![p.x, p.y]).collect())
                    }
                })
                .collect(),
        ),
        shapefile::Shape::PolygonM(poly) => classify_shapefile_rings(
            poly.rings()
                .iter()
                .map(|r| match r {
                    shapefile::PolygonRing::Outer(pts) => {
                        (true, pts.iter().map(|p| vec![p.x, p.y]).collect())
                    }
                    shapefile::PolygonRing::Inner(pts) => {
                        (false, pts.iter().map(|p| vec![p.x, p.y]).collect())
                    }
                })
                .collect(),
        ),
        shapefile::Shape::PolygonZ(poly) => classify_shapefile_rings(
            poly.rings()
                .iter()
                .map(|r| match r {
                    shapefile::PolygonRing::Outer(pts) => {
                        (true, pts.iter().map(|p| vec![p.x, p.y, p.z]).collect())
                    }
                    shapefile::PolygonRing::Inner(pts) => {
                        (false, pts.iter().map(|p| vec![p.x, p.y, p.z]).collect())
                    }
                })
                .collect(),
        ),
        shapefile::Shape::Multipoint(mp) => Ok(Geometry::new(Value::MultiPoint(
            mp.points().iter().map(|p| vec![p.x, p.y]).collect(),
        ))),
        shapefile::Shape::MultipointM(mp) => Ok(Geometry::new(Value::MultiPoint(
            mp.points().iter().map(|p| vec![p.x, p.y]).collect(),
        ))),
        shapefile::Shape::MultipointZ(mp) => Ok(Geometry::new(Value::MultiPoint(
            mp.points().iter().map(|p| vec![p.x, p.y, p.z]).collect(),
        ))),
        shapefile::Shape::NullShape => Err("NullShape skipped".into()),
        _ => Err("Unsupported Shapefile geometry variant".into()),
    }
}

fn polyline_parts(coords: Vec<Vec<Vec<f64>>>) -> Result<Geometry, String> {
    if coords.is_empty() {
        return Err("Empty polyline".into());
    }
    if coords.len() == 1 {
        Ok(Geometry::new(Value::LineString(
            coords.into_iter().next().unwrap(),
        )))
    } else {
        Ok(Geometry::new(Value::MultiLineString(coords)))
    }
}

/// Separate ESRI Shapefile rings (`Outer` = exterior islands, `Inner` = holes)
/// into a valid GeoJSON `Polygon` or `MultiPolygon`.
fn classify_shapefile_rings(rings: Vec<(bool, Vec<Vec<f64>>)>) -> Result<Geometry, String> {
    let mut outers: Vec<Vec<Vec<f64>>> = Vec::new();
    let mut inners: Vec<Vec<Vec<f64>>> = Vec::new();

    for (is_outer, mut pts) in rings {
        if pts.len() < 3 {
            continue;
        }
        ensure_ring_closed(&mut pts);
        if is_outer {
            outers.push(pts);
        } else {
            inners.push(pts);
        }
    }

    // Tolerate non-conformant shapefiles with inverted winding order.
    if outers.is_empty() && !inners.is_empty() {
        outers = std::mem::take(&mut inners);
    }
    if outers.is_empty() {
        return Err("Polygon shape contains no valid rings".into());
    }

    // Fast path: single outer polygon.
    if outers.len() == 1 {
        let mut poly_rings = Vec::with_capacity(1 + inners.len());
        poly_rings.push(outers.into_iter().next().unwrap());
        poly_rings.extend(inners);
        return Ok(Geometry::new(Value::Polygon(poly_rings)));
    }

    // MultiPolygon: assign each hole to the exterior polygon containing its first vertex.
    let geo_outers: Vec<GeoPoly<f64>> = outers
        .iter()
        .map(|ring| {
            GeoPoly::new(
                GeoLine::new(
                    ring.iter()
                        .filter(|c| c.len() >= 2)
                        .map(|c| Coord { x: c[0], y: c[1] })
                        .collect(),
                ),
                vec![],
            )
        })
        .collect();

    let mut polys: Vec<Vec<Vec<Vec<f64>>>> = outers.into_iter().map(|o| vec![o]).collect();

    for hole in inners {
        let target_idx = hole
            .first()
            .filter(|c| c.len() >= 2)
            .and_then(|c| {
                let pt = GeoPoint::new(c[0], c[1]);
                geo_outers.iter().position(|poly| poly.contains(&pt))
            })
            .unwrap_or(0);
        polys[target_idx].push(hole);
    }

    Ok(Geometry::new(Value::MultiPolygon(polys)))
}
