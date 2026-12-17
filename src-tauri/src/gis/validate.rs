//! Centralized input validation, resource limits, and panic-free geometry
//! conversion helpers shared across ingestion and geoprocessing modules.

use geo::{
    Coord, Geometry as GeoGeom, GeometryCollection as GeoGeomCollection, LineString as GeoLine,
    MultiLineString as GeoMultiLine, MultiPoint as GeoMultiPoint, MultiPolygon as GeoMultiPoly,
    Point as GeoPoint, Polygon as GeoPoly,
};
use geojson::{FeatureCollection, Geometry, Value as GeoValue};
use std::io::Read;

/// Maximum accepted raw import payload size (50 MiB).
pub const MAX_IMPORT_PAYLOAD_BYTES: usize = 50 * 1024 * 1024;
/// Maximum accepted base64 string size (~68 MiB for a 50 MiB binary).
pub const MAX_BASE64_PAYLOAD_BYTES: usize = 70 * 1024 * 1024;
/// Maximum uncompressed bytes extracted from a single ZIP/KMZ member (100 MiB).
pub const MAX_DECOMPRESSED_BYTES: usize = 100 * 1024 * 1024;
/// Maximum entries scanned inside an untrusted ZIP/KMZ archive.
pub const MAX_ZIP_ENTRIES: usize = 10_000;
/// Maximum recursion depth for nested WKB, XML, GeoJSON GeometryCollections,
/// expression trees, and simplification algorithms.
pub const MAX_RECURSION_DEPTH: usize = 64;
/// Maximum XML nodes allocated while building a KML/GPX DOM tree.
pub const MAX_XML_NODES: usize = 500_000;
/// Maximum pixel count for a raster grid (25M cells ≈ 200 MB as f64).
pub const MAX_RASTER_CELLS: usize = 25_000_000;
/// Maximum single dimension (width or height) for a raster grid.
pub const MAX_RASTER_DIM: usize = 20_000;
/// Maximum feature count accepted from a single GeoPackage / file import.
pub const MAX_FEATURES: usize = 250_000;
/// Maximum segments allowed in point/line/polygon buffering.
pub const MAX_BUFFER_STEPS: usize = 256;
/// Maximum rows returned by the SQL console.
pub const MAX_SQL_ROWS: usize = 5_000;

/// Safely extract finite `(lng, lat)` from a GeoJSON position slice.
#[inline]
pub fn coord_xy(c: &[f64]) -> Option<(f64, f64)> {
    let &x = c.first()?;
    let &y = c.get(1)?;
    if x.is_finite() && y.is_finite() {
        Some((x, y))
    } else {
        None
    }
}

/// Validate that a floating-point parameter is finite.
pub fn validate_finite(v: f64, label: &str) -> Result<f64, String> {
    if v.is_finite() {
        Ok(v)
    } else {
        Err(format!("{label} must be a finite number"))
    }
}

/// Validate that a floating-point parameter is finite and strictly positive (> 0).
pub fn validate_positive_finite(v: f64, label: &str) -> Result<f64, String> {
    if v.is_finite() && v > 0.0 {
        Ok(v)
    } else {
        Err(format!("{label} must be a finite number greater than 0"))
    }
}

/// Validate that a floating-point parameter is finite and non-negative (>= 0).
pub fn validate_non_negative_finite(v: f64, label: &str) -> Result<f64, String> {
    if v.is_finite() && v >= 0.0 {
        Ok(v)
    } else {
        Err(format!("{label} must be a finite non-negative number"))
    }
}

/// Enforce an upper bound on raw byte payloads before decoding/parsing.
pub fn validate_payload_size(len: usize, max: usize, label: &str) -> Result<(), String> {
    if len > max {
        return Err(format!(
            "{label} exceeds maximum allowed size of {} MiB",
            max / (1024 * 1024)
        ));
    }
    Ok(())
}

/// Read at most `max_bytes` from `reader`, returning an error instead of
/// exhausting memory if the stream produces more bytes (ZIP/KMZ bomb guard).
pub fn read_bounded<R: Read>(reader: R, max_bytes: usize, label: &str) -> Result<Vec<u8>, String> {
    let mut limited = reader.take((max_bytes as u64).saturating_add(1));
    let mut buf = Vec::new();
    limited
        .read_to_end(&mut buf)
        .map_err(|e| format!("failed to read {label}: {e}"))?;
    if buf.len() > max_bytes {
        return Err(format!(
            "{label} exceeds maximum decompressed size of {} MiB",
            max_bytes / (1024 * 1024)
        ));
    }
    Ok(buf)
}

/// Read a bounded UTF-8 string from `reader`.
pub fn read_bounded_string<R: Read>(
    reader: R,
    max_bytes: usize,
    label: &str,
) -> Result<String, String> {
    let bytes = read_bounded(reader, max_bytes, label)?;
    String::from_utf8(bytes).map_err(|e| format!("{label} is not valid UTF-8: {e}"))
}

/// Validate a GeoJSON geometry recursively: enforces depth limits and ensures
/// every coordinate has at least 2 finite elements.
pub fn validate_geometry(geom: &Geometry, depth: usize) -> Result<(), String> {
    if depth > MAX_RECURSION_DEPTH {
        return Err("geometry nesting exceeds maximum depth".into());
    }
    match &geom.value {
        GeoValue::Point(c) => validate_pos(c),
        GeoValue::MultiPoint(pts) => pts.iter().try_for_each(|c| validate_pos(c)),
        GeoValue::LineString(pts) => pts.iter().try_for_each(|c| validate_pos(c)),
        GeoValue::MultiLineString(lines) => lines
            .iter()
            .try_for_each(|l| l.iter().try_for_each(|c| validate_pos(c))),
        GeoValue::Polygon(rings) => rings
            .iter()
            .try_for_each(|r| r.iter().try_for_each(|c| validate_pos(c))),
        GeoValue::MultiPolygon(polys) => polys.iter().try_for_each(|p| {
            p.iter()
                .try_for_each(|r| r.iter().try_for_each(|c| validate_pos(c)))
        }),
        GeoValue::GeometryCollection(geoms) => geoms
            .iter()
            .try_for_each(|g| validate_geometry(g, depth + 1)),
    }
}

fn validate_pos(c: &[f64]) -> Result<(), String> {
    if c.len() < 2 {
        return Err("coordinate must contain at least [lng, lat]".into());
    }
    if !c[0].is_finite() || !c[1].is_finite() {
        return Err("coordinate values must be finite numbers".into());
    }
    Ok(())
}

/// Validate every geometry in a FeatureCollection.
pub fn validate_feature_collection(fc: &FeatureCollection) -> Result<(), String> {
    if fc.features.len() > MAX_FEATURES {
        return Err(format!(
            "feature count {} exceeds maximum of {MAX_FEATURES}",
            fc.features.len()
        ));
    }
    for feature in &fc.features {
        if let Some(ref geom) = feature.geometry {
            validate_geometry(geom, 0)?;
        }
    }
    Ok(())
}

/// Extract all finite `(lng, lat)` coordinate pairs from a GeoJSON geometry
/// with recursion-depth protection.
pub fn extract_valid_coords(geom: &Geometry, out: &mut Vec<(f64, f64)>) {
    extract_valid_coords_inner(&geom.value, 0, out);
}

pub fn extract_valid_coords_value(val: &GeoValue, out: &mut Vec<(f64, f64)>) {
    extract_valid_coords_inner(val, 0, out);
}

fn extract_valid_coords_inner(val: &GeoValue, depth: usize, out: &mut Vec<(f64, f64)>) {
    if depth > MAX_RECURSION_DEPTH {
        return;
    }
    match val {
        GeoValue::Point(c) => {
            if let Some(xy) = coord_xy(c) {
                out.push(xy);
            }
        }
        GeoValue::MultiPoint(pts) | GeoValue::LineString(pts) => {
            for c in pts {
                if let Some(xy) = coord_xy(c) {
                    out.push(xy);
                }
            }
        }
        GeoValue::MultiLineString(lines) | GeoValue::Polygon(lines) => {
            for l in lines {
                for c in l {
                    if let Some(xy) = coord_xy(c) {
                        out.push(xy);
                    }
                }
            }
        }
        GeoValue::MultiPolygon(polys) => {
            for p in polys {
                for r in p {
                    for c in r {
                        if let Some(xy) = coord_xy(c) {
                            out.push(xy);
                        }
                    }
                }
            }
        }
        GeoValue::GeometryCollection(geoms) => {
            for g in geoms {
                extract_valid_coords_inner(&g.value, depth + 1, out);
            }
        }
    }
}

/// Convert a GeoJSON ring into a `geo::LineString`, skipping malformed coords.
pub fn ring_to_geo_linestring(ring: &[Vec<f64>]) -> GeoLine<f64> {
    let coords: Vec<Coord<f64>> = ring
        .iter()
        .filter_map(|c| coord_xy(c).map(|(x, y)| Coord { x, y }))
        .collect();
    GeoLine::new(coords)
}

/// Convert GeoJSON polygon rings into a `geo::Polygon` safely (returns `None`
/// for empty or degenerate `< 3`-vertex outer rings).
pub fn rings_to_geo_polygon(rings: &[Vec<Vec<f64>>]) -> Option<GeoPoly<f64>> {
    let outer_raw = rings.first()?;
    let outer = ring_to_geo_linestring(outer_raw);
    if outer.0.len() < 3 {
        return None;
    }
    let interiors: Vec<GeoLine<f64>> = rings[1..]
        .iter()
        .map(|r| ring_to_geo_linestring(r))
        .filter(|ls| ls.0.len() >= 3)
        .collect();
    Some(GeoPoly::new(outer, interiors))
}

/// Convert any GeoJSON `Geometry` into a `geo::Geometry<f64>` safely.
pub fn geojson_to_geo(geom: &Geometry) -> Option<GeoGeom<f64>> {
    geojson_value_to_geo(&geom.value, 0)
}

fn geojson_value_to_geo(val: &GeoValue, depth: usize) -> Option<GeoGeom<f64>> {
    if depth > MAX_RECURSION_DEPTH {
        return None;
    }
    match val {
        GeoValue::Point(c) => coord_xy(c).map(|(x, y)| GeoGeom::Point(GeoPoint::new(x, y))),
        GeoValue::MultiPoint(pts) => {
            let v: Vec<GeoPoint<f64>> = pts
                .iter()
                .filter_map(|c| coord_xy(c).map(|(x, y)| GeoPoint::new(x, y)))
                .collect();
            (!v.is_empty()).then(|| GeoGeom::MultiPoint(GeoMultiPoint::new(v)))
        }
        GeoValue::LineString(pts) => {
            let ls = ring_to_geo_linestring(pts);
            (ls.0.len() >= 2).then_some(GeoGeom::LineString(ls))
        }
        GeoValue::MultiLineString(lines) => {
            let v: Vec<GeoLine<f64>> = lines
                .iter()
                .map(|l| ring_to_geo_linestring(l))
                .filter(|ls| ls.0.len() >= 2)
                .collect();
            (!v.is_empty()).then(|| GeoGeom::MultiLineString(GeoMultiLine::new(v)))
        }
        GeoValue::Polygon(rings) => rings_to_geo_polygon(rings).map(GeoGeom::Polygon),
        GeoValue::MultiPolygon(polys) => {
            let v: Vec<GeoPoly<f64>> = polys
                .iter()
                .filter_map(|r| rings_to_geo_polygon(r))
                .collect();
            (!v.is_empty()).then(|| GeoGeom::MultiPolygon(GeoMultiPoly::new(v)))
        }
        GeoValue::GeometryCollection(geoms) => {
            let v: Vec<GeoGeom<f64>> = geoms
                .iter()
                .filter_map(|g| geojson_value_to_geo(&g.value, depth + 1))
                .collect();
            (!v.is_empty()).then(|| GeoGeom::GeometryCollection(GeoGeomCollection::new_from(v)))
        }
    }
}

/// Convert a `geo::Polygon<f64>` back to GeoJSON polygon ring coordinates.
pub fn geo_polygon_to_rings(poly: &GeoPoly<f64>) -> Vec<Vec<Vec<f64>>> {
    let mut rings = Vec::with_capacity(1 + poly.interiors().len());
    rings.push(poly.exterior().0.iter().map(|c| vec![c.x, c.y]).collect());
    for inner in poly.interiors() {
        rings.push(inner.0.iter().map(|c| vec![c.x, c.y]).collect());
    }
    rings
}

/// Convert a `geo::MultiPolygon<f64>` to a GeoJSON `Value` (unwrapping single
/// polygons to `Polygon` when appropriate or returning `MultiPolygon`).
pub fn geo_multipolygon_to_value(mp: &GeoMultiPoly<f64>) -> GeoValue {
    GeoValue::MultiPolygon(mp.0.iter().map(geo_polygon_to_rings).collect())
}

/// Check that a GeoJSON ring is properly closed (first == last) and push
/// the closing vertex if missing.
pub fn ensure_ring_closed(ring: &mut Vec<Vec<f64>>) {
    if ring.len() >= 3 {
        if let (Some(first), Some(last)) = (ring.first().cloned(), ring.last()) {
            if first != *last {
                ring.push(first);
            }
        }
    }
}

/// Convert a `geojson::Geometry` into a bounding box `[min_lng, min_lat, max_lng, max_lat]`.
pub fn geometry_bbox(geom: &Geometry) -> Option<[f64; 4]> {
    let mut coords = Vec::new();
    extract_valid_coords(geom, &mut coords);
    coords_bbox(&coords)
}

/// Compute `[min_lng, min_lat, max_lng, max_lat]` for a slice of finite `(lng, lat)` pairs.
pub fn coords_bbox(coords: &[(f64, f64)]) -> Option<[f64; 4]> {
    if coords.is_empty() {
        return None;
    }
    let mut min_x = f64::INFINITY;
    let mut min_y = f64::INFINITY;
    let mut max_x = f64::NEG_INFINITY;
    let mut max_y = f64::NEG_INFINITY;
    for &(x, y) in coords {
        if x.is_finite() && y.is_finite() {
            min_x = min_x.min(x);
            min_y = min_y.min(y);
            max_x = max_x.max(x);
            max_y = max_y.max(y);
        }
    }
    if min_x.is_finite() && max_x.is_finite() {
        Some([min_x, min_y, max_x, max_y])
    } else {
        None
    }
}

/// Return current UTC timestamp in RFC 3339 format using `time` or `jiff`.
pub fn now_rfc3339() -> String {
    jiff::Timestamp::now().to_string()
}

/// Lightweight bounding-box entry for `rstar 0.14` R-trees (where raw `AABB`
/// does not implement `RTreeObject` directly).
#[derive(Debug, Clone, Copy)]
pub struct IndexedBox {
    pub envelope: rstar::AABB<[f64; 2]>,
    pub index: usize,
}

impl IndexedBox {
    #[inline]
    pub fn from_corners(min: [f64; 2], max: [f64; 2], index: usize) -> Self {
        Self {
            envelope: rstar::AABB::from_corners(min, max),
            index,
        }
    }
}

impl rstar::RTreeObject for IndexedBox {
    type Envelope = rstar::AABB<[f64; 2]>;

    #[inline]
    fn envelope(&self) -> Self::Envelope {
        self.envelope
    }
}
