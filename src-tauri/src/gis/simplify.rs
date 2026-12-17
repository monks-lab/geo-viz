//! Iterative, ring-preserving Douglas-Peucker simplification via `geo::Simplify`.
//!
//! Eliminates stack overflow on long polylines and prevents polygons from
//! collapsing into invalid 2-vertex rings.

use crate::gis::validate::{
    ensure_ring_closed, ring_to_geo_linestring, rings_to_geo_polygon, validate_finite,
};
use geo::Simplify;
use geojson::{Feature, FeatureCollection, Geometry, Value as GeoValue};
use serde_json::Map;

pub fn simplify_geometries(
    fc: &FeatureCollection,
    tolerance_deg: f64,
) -> Result<(FeatureCollection, serde_json::Value), String> {
    let tolerance_deg = validate_finite(tolerance_deg, "tolerance_deg")?;
    let tolerance = if tolerance_deg <= 0.0 {
        0.001
    } else {
        tolerance_deg
    };
    let mut simplified_features = Vec::with_capacity(fc.features.len());
    let mut initial_vertices = 0usize;
    let mut final_vertices = 0usize;

    for feature in &fc.features {
        if let Some(ref geom) = feature.geometry {
            let (new_geom, in_v, out_v) = simplify_geom(geom, tolerance);
            initial_vertices += in_v;
            final_vertices += out_v;

            let mut props = feature.properties.clone().unwrap_or_else(Map::new);
            props.insert(
                "simplified_tolerance".to_string(),
                serde_json::json!(tolerance),
            );
            props.insert("original_vertices".to_string(), serde_json::json!(in_v));
            props.insert("simplified_vertices".to_string(), serde_json::json!(out_v));

            simplified_features.push(Feature {
                bbox: None,
                geometry: Some(new_geom),
                id: feature.id.clone(),
                properties: Some(props),
                foreign_members: None,
            });
        }
    }

    let out_fc = FeatureCollection {
        bbox: None,
        features: simplified_features,
        foreign_members: None,
    };

    let reduction_pct = if initial_vertices > 0 {
        100.0 * (1.0 - (final_vertices as f64 / initial_vertices as f64))
    } else {
        0.0
    };

    let summary = serde_json::json!({
        "input_features": fc.features.len(),
        "tolerance": tolerance,
        "initial_vertices": initial_vertices,
        "final_vertices": final_vertices,
        "vertex_reduction_percent": (reduction_pct * 10.0).round() / 10.0
    });

    Ok((out_fc, summary))
}

fn simplify_line(coords: &[Vec<f64>], tolerance: f64) -> Vec<Vec<f64>> {
    let ls = ring_to_geo_linestring(coords);
    if ls.0.len() <= 2 {
        return ls.0.into_iter().map(|c| vec![c.x, c.y]).collect();
    }
    let simp = ls.simplify(tolerance);
    simp.0.into_iter().map(|c| vec![c.x, c.y]).collect()
}

fn simplify_polygon_rings(
    rings: &[Vec<Vec<f64>>],
    tolerance: f64,
) -> (Vec<Vec<Vec<f64>>>, usize, usize) {
    let in_count: usize = rings.iter().map(Vec::len).sum();
    let Some(poly) = rings_to_geo_polygon(rings) else {
        return (rings.to_vec(), in_count, in_count);
    };
    let simp = poly.simplify(tolerance);
    let mut out_rings = Vec::new();

    let mut ext: Vec<Vec<f64>> = simp.exterior().0.iter().map(|c| vec![c.x, c.y]).collect();
    ensure_ring_closed(&mut ext);
    if ext.len() >= 4 {
        out_rings.push(ext);
    } else if let Some(orig_outer) = rings.first() {
        // Never collapse a valid polygon into an invalid <4-vertex ring.
        out_rings.push(orig_outer.clone());
    }

    for inner in simp.interiors() {
        let mut r: Vec<Vec<f64>> = inner.0.iter().map(|c| vec![c.x, c.y]).collect();
        ensure_ring_closed(&mut r);
        if r.len() >= 4 {
            out_rings.push(r);
        }
    }

    let out_count: usize = out_rings.iter().map(Vec::len).sum();
    (out_rings, in_count, out_count)
}

fn simplify_geom(geom: &Geometry, tolerance: f64) -> (Geometry, usize, usize) {
    match &geom.value {
        GeoValue::LineString(coords) => {
            let in_count = coords.len();
            let simplified = simplify_line(coords, tolerance);
            let out_count = simplified.len();
            (
                Geometry::new(GeoValue::LineString(simplified)),
                in_count,
                out_count,
            )
        }
        GeoValue::MultiLineString(lines) => {
            let mut new_lines = Vec::with_capacity(lines.len());
            let mut in_count = 0;
            let mut out_count = 0;
            for l in lines {
                in_count += l.len();
                let simp = simplify_line(l, tolerance);
                out_count += simp.len();
                new_lines.push(simp);
            }
            (
                Geometry::new(GeoValue::MultiLineString(new_lines)),
                in_count,
                out_count,
            )
        }
        GeoValue::Polygon(rings) => {
            let (new_rings, in_count, out_count) = simplify_polygon_rings(rings, tolerance);
            (
                Geometry::new(GeoValue::Polygon(new_rings)),
                in_count,
                out_count,
            )
        }
        GeoValue::MultiPolygon(polys) => {
            let mut new_polys = Vec::with_capacity(polys.len());
            let mut in_count = 0;
            let mut out_count = 0;
            for p in polys {
                let (new_rings, ic, oc) = simplify_polygon_rings(p, tolerance);
                in_count += ic;
                out_count += oc;
                new_polys.push(new_rings);
            }
            (
                Geometry::new(GeoValue::MultiPolygon(new_polys)),
                in_count,
                out_count,
            )
        }
        _ => (geom.clone(), 1, 1),
    }
}
