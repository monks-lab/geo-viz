use crate::gis::validate::{coord_xy, rings_to_geo_polygon, validate_finite};
use crate::models::MeasureResult;
use geo::GeodesicArea;
use geojson::{Feature, FeatureCollection, Geometry, Value as GeoValue};
use serde_json::Map;
use std::collections::HashMap;

/// WGS84 mean Earth radius (meters) for spherical haversine distances.
pub const EARTH_RADIUS_M: f64 = 6_371_008.8;

pub fn calculate_metrics(
    fc: &FeatureCollection,
) -> Result<(FeatureCollection, serde_json::Value), String> {
    let mut total_area_sqm = 0.0;
    let mut total_length_m = 0.0;
    let mut enriched_features = Vec::with_capacity(fc.features.len());

    let mut numeric_stats: HashMap<String, Vec<f64>> = HashMap::new();

    for feature in &fc.features {
        let (area_sqm, length_m) = feature
            .geometry
            .as_ref()
            .map(geometry_area_and_length)
            .unwrap_or((0.0, 0.0));

        total_area_sqm += area_sqm;
        total_length_m += length_m;

        let mut props = feature.properties.clone().unwrap_or_else(Map::new);
        if area_sqm > 0.0 {
            props.insert(
                "area_sqkm".to_string(),
                serde_json::json!((area_sqm / 1_000_000.0 * 1000.0).round() / 1000.0),
            );
            props.insert(
                "area_hectares".to_string(),
                serde_json::json!((area_sqm / 10_000.0 * 100.0).round() / 100.0),
            );
            props.insert(
                "perimeter_km".to_string(),
                serde_json::json!((length_m / 1000.0 * 1000.0).round() / 1000.0),
            );
        } else if length_m > 0.0 {
            props.insert(
                "length_km".to_string(),
                serde_json::json!((length_m / 1000.0 * 1000.0).round() / 1000.0),
            );
            props.insert(
                "length_miles".to_string(),
                serde_json::json!((length_m / 1609.344 * 1000.0).round() / 1000.0),
            );
        }

        for (k, v) in &props {
            if let Some(n) = v.as_f64() {
                if n.is_finite() {
                    numeric_stats.entry(k.clone()).or_default().push(n);
                }
            }
        }

        enriched_features.push(Feature {
            bbox: feature.bbox.clone(),
            geometry: feature.geometry.clone(),
            id: feature.id.clone(),
            properties: Some(props),
            foreign_members: feature.foreign_members.clone(),
        });
    }

    let mut stats_summary = Map::new();
    for (k, vals) in numeric_stats {
        if !vals.is_empty() {
            let count = vals.len();
            let sum: f64 = vals.iter().sum();
            let mean = sum / (count as f64);
            let min = vals.iter().cloned().fold(f64::INFINITY, f64::min);
            let max = vals.iter().cloned().fold(f64::NEG_INFINITY, f64::max);

            stats_summary.insert(
                k,
                serde_json::json!({
                    "count": count,
                    "min": (min * 100.0).round() / 100.0,
                    "max": (max * 100.0).round() / 100.0,
                    "mean": (mean * 100.0).round() / 100.0,
                    "sum": (sum * 100.0).round() / 100.0
                }),
            );
        }
    }

    let summary = serde_json::json!({
        "feature_count": fc.features.len(),
        "total_area_sqm": (total_area_sqm * 100.0).round() / 100.0,
        "total_area_sqkm": (total_area_sqm / 1_000_000.0 * 1000.0).round() / 1000.0,
        "total_length_m": (total_length_m * 100.0).round() / 100.0,
        "total_length_km": (total_length_m / 1000.0 * 1000.0).round() / 1000.0,
        "attribute_statistics": stats_summary
    });

    let out_fc = FeatureCollection {
        bbox: fc.bbox.clone(),
        features: enriched_features,
        foreign_members: None,
    };

    Ok((out_fc, summary))
}

fn geometry_area_and_length(geom: &Geometry) -> (f64, f64) {
    match &geom.value {
        GeoValue::Polygon(rings) => {
            let area = polygon_spherical_area(rings);
            let perim = rings
                .first()
                .map(|r| linestring_geodesic_length(r))
                .unwrap_or(0.0);
            (area, perim)
        }
        GeoValue::MultiPolygon(polys) => {
            let mut area = 0.0;
            let mut perim = 0.0;
            for rings in polys {
                area += polygon_spherical_area(rings);
                if let Some(outer) = rings.first() {
                    perim += linestring_geodesic_length(outer);
                }
            }
            (area, perim)
        }
        GeoValue::LineString(coords) => (0.0, linestring_geodesic_length(coords)),
        GeoValue::MultiLineString(lines) => (
            0.0,
            lines.iter().map(|l| linestring_geodesic_length(l)).sum(),
        ),
        GeoValue::GeometryCollection(geoms) => geoms.iter().fold((0.0, 0.0), |(a, l), g| {
            let (ga, gl) = geometry_area_and_length(g);
            (a + ga, l + gl)
        }),
        _ => (0.0, 0.0),
    }
}

/// Total WGS84 geodesic surface area (km²) of every polygon in a collection.
pub fn collection_spherical_area_sqkm(fc: &FeatureCollection) -> f64 {
    let mut total = 0.0;
    for feature in &fc.features {
        if let Some(ref geom) = feature.geometry {
            total += geometry_area_and_length(geom).0;
        }
    }
    (total / 1_000_000.0 * 1000.0).round() / 1000.0
}

/// Haversine geodesic distance in meters between `[lng, lat]` pairs.
/// Clamps intermediate radicands to prevent `NaN` on antipodal points.
pub fn haversine_distance(p1: &[f64], p2: &[f64]) -> f64 {
    let (Some((lng1, lat1_deg)), Some((lng2, lat2_deg))) = (coord_xy(p1), coord_xy(p2)) else {
        return 0.0;
    };
    let lat1 = lat1_deg.to_radians();
    let lat2 = lat2_deg.to_radians();
    let dlat = (lat2_deg - lat1_deg).to_radians();
    let dlng = (lng2 - lng1).to_radians();

    let a = ((dlat / 2.0).sin().powi(2) + lat1.cos() * lat2.cos() * (dlng / 2.0).sin().powi(2))
        .clamp(0.0, 1.0);
    let c = 2.0 * a.sqrt().atan2((1.0 - a).sqrt());
    EARTH_RADIUS_M * c
}

/// Forward initial compass bearing in degrees `[0, 360)` from `p1` to `p2`.
pub fn initial_bearing_deg(p1: (f64, f64), p2: (f64, f64)) -> f64 {
    let lat1 = p1.1.to_radians();
    let lat2 = p2.1.to_radians();
    let dlng = (p2.0 - p1.0).to_radians();
    let y = dlng.sin() * lat2.cos();
    let x = lat1.cos() * lat2.sin() - lat1.sin() * lat2.cos() * dlng.cos();
    (y.atan2(x).to_degrees() + 360.0) % 360.0
}

pub fn linestring_geodesic_length(coords: &[Vec<f64>]) -> f64 {
    if coords.len() < 2 {
        return 0.0;
    }
    let mut len = 0.0;
    for pair in coords.windows(2) {
        len += haversine_distance(&pair[0], &pair[1]);
    }
    len
}

/// WGS84 ellipsoid geodesic polygon area (m²), properly accounting for holes
/// and antimeridian geometry via Karney's `geo::GeodesicArea`.
pub fn polygon_spherical_area(rings: &[Vec<Vec<f64>>]) -> f64 {
    let Some(poly) = rings_to_geo_polygon(rings) else {
        return 0.0;
    };
    let area = poly.geodesic_area_unsigned();
    if area.is_finite() && area >= 0.0 {
        area
    } else {
        // Fallback to corrected Chamberlain-Duquette spherical area (/ 2.0)
        fallback_polygon_spherical_area(rings)
    }
}

fn fallback_polygon_spherical_area(rings: &[Vec<Vec<f64>>]) -> f64 {
    if rings.is_empty() {
        return 0.0;
    }
    let mut area = ring_spherical_area(&rings[0]);
    for hole in &rings[1..] {
        area -= ring_spherical_area(hole);
    }
    area.max(0.0)
}

fn ring_spherical_area(ring: &[Vec<f64>]) -> f64 {
    let n = ring.len();
    if n < 3 {
        return 0.0;
    }

    let mut total = 0.0;
    for i in 0..n {
        let (Some((lng1, lat1)), Some((lng2, lat2))) =
            (coord_xy(&ring[i]), coord_xy(&ring[(i + 1) % n]))
        else {
            continue;
        };
        let lambda1 = lng1.to_radians();
        let phi1 = lat1.to_radians();
        let lambda2 = lng2.to_radians();
        let phi2 = lat2.to_radians();

        let d_lambda = lambda2 - lambda1;
        total += d_lambda * (2.0 + phi1.sin() + phi2.sin());
    }

    // Factor is R^2 / 2.0 (fixed from v3's erroneous / 4.0 which halved all areas).
    total.abs() * EARTH_RADIUS_M * EARTH_RADIUS_M / 2.0
}

/// Backend geodesic measurement tool supporting `"distance"`/`"line"` and
/// `"area"`/`"polygon"` modes with `[lng, lat]` coordinate arrays.
pub fn measure_geometry(mode: &str, coords: &[[f64; 2]]) -> Result<MeasureResult, String> {
    for &[lng, lat] in coords {
        validate_finite(lng, "longitude")?;
        validate_finite(lat, "latitude")?;
    }
    let normalized = mode.trim().to_ascii_lowercase();
    let vertex_count = coords.len();
    if vertex_count == 0 {
        return Ok(MeasureResult {
            mode: normalized,
            length_meters: 0.0,
            area_sq_meters: 0.0,
            perimeter_meters: 0.0,
            bearing_deg: None,
            vertex_count: 0,
        });
    }

    let mut path_len = 0.0;
    for pair in coords.windows(2) {
        path_len += haversine_distance(&pair[0], &pair[1]);
    }
    let bearing_deg = if vertex_count >= 2 {
        let a = coords[vertex_count - 2];
        let b = coords[vertex_count - 1];
        Some((initial_bearing_deg((a[0], a[1]), (b[0], b[1])) * 100.0).round() / 100.0)
    } else {
        None
    };

    match normalized.as_str() {
        "area" | "polygon" => {
            if vertex_count < 3 {
                return Ok(MeasureResult {
                    mode: "area".into(),
                    length_meters: path_len,
                    area_sq_meters: 0.0,
                    perimeter_meters: path_len,
                    bearing_deg,
                    vertex_count,
                });
            }
            let mut ring: Vec<Vec<f64>> = coords.iter().map(|c| vec![c[0], c[1]]).collect();
            if ring.first() != ring.last() {
                ring.push(ring[0].clone());
            }
            let perimeter = linestring_geodesic_length(&ring);
            let area = polygon_spherical_area(&[ring]);
            Ok(MeasureResult {
                mode: "area".into(),
                length_meters: perimeter,
                area_sq_meters: area,
                perimeter_meters: perimeter,
                bearing_deg,
                vertex_count,
            })
        }
        "distance" | "line" | "polyline" => Ok(MeasureResult {
            mode: "distance".into(),
            length_meters: path_len,
            area_sq_meters: 0.0,
            perimeter_meters: path_len,
            bearing_deg,
            vertex_count,
        }),
        other => Err(format!(
            "unsupported measurement mode '{other}' (expected 'distance' or 'area')"
        )),
    }
}
