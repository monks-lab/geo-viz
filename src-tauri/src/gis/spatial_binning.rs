//! Spatial binning & density aggregation (true edge-sharing axial hexagons
//! or square grid cells).

use crate::gis::centroid::compute_geom_centroid;
use crate::gis::validate::{coord_xy, coords_bbox, validate_finite};
use geojson::{Feature, FeatureCollection, Geometry, Value as GeoValue};
use serde_json::Map;
use std::collections::HashMap;

const METERS_PER_DEG_LAT: f64 = 111_132.954;

pub fn calculate_spatial_binning(
    fc: &FeatureCollection,
    grid_type: &str, // "hex" | "hexbin" | "square"
    cell_size_km: f64,
) -> Result<(FeatureCollection, serde_json::Value), String> {
    let cell_size_km = validate_finite(cell_size_km, "cell_size_km")?;
    let cell_size_km = if cell_size_km <= 0.0 {
        10.0
    } else {
        cell_size_km.clamp(0.05, 5_000.0)
    };

    // Normalize grid type: accept "hex", "hexbin", "hexagon", or "square".
    let is_square = matches!(
        grid_type.trim().to_ascii_lowercase().as_str(),
        "square" | "grid" | "rect"
    );
    let canonical_type = if is_square { "square" } else { "hexbin" };

    // 1. Extract valid point coordinates (centroids for non-point geometries).
    let mut points: Vec<(f64, f64)> = Vec::new();
    for f in &fc.features {
        if let Some(ref geom) = f.geometry {
            match &geom.value {
                GeoValue::Point(c) => {
                    if let Some(xy) = coord_xy(c) {
                        points.push(xy);
                    }
                }
                GeoValue::MultiPoint(pts) => {
                    for p in pts {
                        if let Some(xy) = coord_xy(p) {
                            points.push(xy);
                        }
                    }
                }
                _ => {
                    if let Some(c) = compute_geom_centroid(geom) {
                        points.push((c[0], c[1]));
                    }
                }
            }
        }
    }

    let [min_x, min_y, max_x, max_y] =
        coords_bbox(&points).ok_or("No valid coordinates available for binning")?;

    let origin_lng = (min_x + max_x) / 2.0;
    let origin_lat = (min_y + max_y) / 2.0;
    let m_per_deg_lng = 111_320.0 * origin_lat.to_radians().cos().abs().max(0.01);
    let cell_m = cell_size_km * 1_000.0;

    let to_local = |lng: f64, lat: f64| -> (f64, f64) {
        (
            (lng - origin_lng) * m_per_deg_lng,
            (lat - origin_lat) * METERS_PER_DEG_LAT,
        )
    };
    let to_geo = |x: f64, y: f64| -> Vec<f64> {
        vec![
            origin_lng + x / m_per_deg_lng,
            (origin_lat + y / METERS_PER_DEG_LAT).clamp(-89.9, 89.9),
        ]
    };

    let mut counts: HashMap<(i64, i64), usize> = HashMap::new();
    let sqrt3 = 3.0_f64.sqrt();
    // Pointy-top hexagon with flat-to-flat diameter = cell_m -> circumradius R = cell_m / sqrt(3).
    let hex_r = cell_m / sqrt3;

    if is_square {
        for &(lng, lat) in &points {
            let (xm, ym) = to_local(lng, lat);
            let ix = (xm / cell_m).floor() as i64;
            let iy = (ym / cell_m).floor() as i64;
            *counts.entry((ix, iy)).or_insert(0) += 1;
        }
    } else {
        for &(lng, lat) in &points {
            let (xm, ym) = to_local(lng, lat);
            let q = ((sqrt3 / 3.0) * xm - (1.0 / 3.0) * ym) / hex_r;
            let r = ((2.0 / 3.0) * ym) / hex_r;
            let (iq, ir) = axial_round(q, r);
            *counts.entry((iq, ir)).or_insert(0) += 1;
        }
    }

    let cell_area_sqkm = if is_square {
        cell_size_km * cell_size_km
    } else {
        // Area of regular hexagon = (3 * sqrt(3) / 2) * R^2
        let r_km = cell_size_km / sqrt3;
        1.5 * sqrt3 * r_km * r_km
    };

    let mut output_features = Vec::with_capacity(counts.len());
    let mut max_count = 0usize;

    for ((ix, iy), count) in counts {
        if count > max_count {
            max_count = count;
        }

        let ring: Vec<Vec<f64>> = if is_square {
            let x0 = ix as f64 * cell_m;
            let y0 = iy as f64 * cell_m;
            let x1 = x0 + cell_m;
            let y1 = y0 + cell_m;
            vec![
                to_geo(x0, y0),
                to_geo(x1, y0),
                to_geo(x1, y1),
                to_geo(x0, y1),
                to_geo(x0, y0),
            ]
        } else {
            // Exact center of pointy-top axial hexagon (iq, ir)
            let cx = hex_r * sqrt3 * (ix as f64 + iy as f64 / 2.0);
            let cy = hex_r * 1.5 * iy as f64;
            let mut hex_ring = Vec::with_capacity(7);
            for k in 0..6 {
                let angle = std::f64::consts::PI / 3.0 * k as f64 + std::f64::consts::PI / 6.0;
                hex_ring.push(to_geo(cx + hex_r * angle.cos(), cy + hex_r * angle.sin()));
            }
            hex_ring.push(hex_ring[0].clone());
            hex_ring
        };

        let density = count as f64 / cell_area_sqkm.max(1e-9);
        let mut props = Map::new();
        props.insert("point_count".to_string(), serde_json::json!(count));
        props.insert(
            "density_per_sqkm".to_string(),
            serde_json::json!((density * 100.0).round() / 100.0),
        );
        props.insert("grid_x".to_string(), serde_json::json!(ix));
        props.insert("grid_y".to_string(), serde_json::json!(iy));
        props.insert("cell_size_km".to_string(), serde_json::json!(cell_size_km));
        props.insert(
            "cell_area_sqkm".to_string(),
            serde_json::json!((cell_area_sqkm * 1000.0).round() / 1000.0),
        );

        output_features.push(Feature {
            bbox: None,
            geometry: Some(Geometry::new(GeoValue::Polygon(vec![ring]))),
            id: None,
            properties: Some(props),
            foreign_members: None,
        });
    }

    let out_fc = FeatureCollection {
        bbox: None,
        features: output_features,
        foreign_members: None,
    };

    let summary = serde_json::json!({
        "grid_type": canonical_type,
        "cell_size_km": cell_size_km,
        "cell_area_sqkm": (cell_area_sqkm * 1000.0).round() / 1000.0,
        "total_bins_generated": out_fc.features.len(),
        "max_points_in_single_bin": max_count
    });

    Ok((out_fc, summary))
}

/// Exact cube-coordinate rounding for fractional axial hex coordinates `(q, r)`.
fn axial_round(q: f64, r: f64) -> (i64, i64) {
    let s = -q - r;
    let mut rq = q.round();
    let mut rr = r.round();
    let rs = s.round();

    let dq = (rq - q).abs();
    let dr = (rr - r).abs();
    let ds = (rs - s).abs();

    if dq > dr && dq > ds {
        rq = -rr - rs;
    } else if dr > ds {
        rr = -rq - rs;
    }
    (rq as i64, rr as i64)
}
