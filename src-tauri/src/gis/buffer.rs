//! Geodesic-scaled vector buffering for Points, LineStrings, and Polygons.
//!
//! Uses a true Minkowski-sum capsule union in local tangent-plane meters
//! (original polygon + rounded vertex disks + edge rectangles) via
//! `geo::BooleanOps`, fixing v3's hollow-ribbon polygon buffer bug.

use crate::gis::validate::{
    coord_xy, geo_multipolygon_to_value, geo_polygon_to_rings, validate_positive_finite,
    MAX_BUFFER_STEPS,
};
use geo::{
    BooleanOps, Coord, LineString as GeoLine, MultiPolygon as GeoMultiPoly, Polygon as GeoPoly,
};
use geojson::{Feature, FeatureCollection, Geometry, Value as GeoValue};
use rayon::prelude::*;
use serde_json::Map;

const METERS_PER_DEG_LAT: f64 = 111_132.954;

pub fn calculate_buffer(
    fc: &FeatureCollection,
    distance_meters: f64,
    steps: usize,
) -> Result<(FeatureCollection, serde_json::Value), String> {
    let distance_meters = validate_positive_finite(distance_meters, "buffer distance_meters")?;
    let steps = if steps < 8 {
        16
    } else {
        steps.min(MAX_BUFFER_STEPS)
    };

    let buffered_features: Vec<Feature> = fc
        .features
        .par_iter()
        .filter_map(|feature| {
            let geom = feature.geometry.as_ref()?;
            let bg = buffer_geometry(geom, distance_meters, steps)?;
            let mut props = feature.properties.clone().unwrap_or_else(Map::new);
            props.insert(
                "buffer_distance_m".to_string(),
                serde_json::json!(distance_meters),
            );
            props.insert(
                "buffer_type".to_string(),
                serde_json::json!("local_metric_buffer"),
            );
            Some(Feature {
                bbox: None,
                geometry: Some(bg),
                id: feature.id.clone(),
                properties: Some(props),
                foreign_members: None,
            })
        })
        .collect();

    let out_fc = FeatureCollection {
        bbox: None,
        features: buffered_features,
        foreign_members: None,
    };

    let output_area_sqkm = crate::gis::metrics::collection_spherical_area_sqkm(&out_fc);
    let summary = serde_json::json!({
        "input_features": fc.features.len(),
        "buffered_features": out_fc.features.len(),
        "buffer_radius_meters": distance_meters,
        "buffer_radius_km": distance_meters / 1000.0,
        "segments": steps,
        "total_buffered_area_sqkm": output_area_sqkm
    });

    Ok((out_fc, summary))
}

fn buffer_geometry(geom: &Geometry, distance_meters: f64, steps: usize) -> Option<Geometry> {
    match &geom.value {
        GeoValue::Point(coords) => {
            let (lng, lat) = coord_xy(coords)?;
            let poly = buffer_point(lng, lat, distance_meters, steps);
            Some(Geometry::new(GeoValue::Polygon(poly)))
        }
        GeoValue::MultiPoint(points) => {
            let polys: Vec<GeoPoly<f64>> = points
                .iter()
                .filter_map(|pt| {
                    let (lng, lat) = coord_xy(pt)?;
                    let rings = buffer_point(lng, lat, distance_meters, steps);
                    crate::gis::validate::rings_to_geo_polygon(&rings)
                })
                .collect();
            let merged = union_polygons(polys);
            (!merged.0.is_empty()).then(|| multipoly_to_geometry(&merged))
        }
        GeoValue::LineString(coords) => {
            let mp = buffer_linestring_mp(coords, distance_meters, steps)?;
            Some(multipoly_to_geometry(&mp))
        }
        GeoValue::MultiLineString(lines) => {
            let mut all = Vec::new();
            for line in lines {
                if let Some(mp) = buffer_linestring_mp(line, distance_meters, steps) {
                    all.extend(mp.0);
                }
            }
            let merged = union_polygons(all);
            (!merged.0.is_empty()).then(|| multipoly_to_geometry(&merged))
        }
        GeoValue::Polygon(rings) => {
            let mp = buffer_polygon_mp(rings, distance_meters, steps)?;
            Some(multipoly_to_geometry(&mp))
        }
        GeoValue::MultiPolygon(polys) => {
            let mut all = Vec::new();
            for rings in polys {
                if let Some(mp) = buffer_polygon_mp(rings, distance_meters, steps) {
                    all.extend(mp.0);
                }
            }
            let merged = union_polygons(all);
            (!merged.0.is_empty()).then(|| multipoly_to_geometry(&merged))
        }
        GeoValue::GeometryCollection(geoms) => {
            let mut all = Vec::new();
            for g in geoms {
                if let Some(bg) = buffer_geometry(g, distance_meters, steps) {
                    match bg.value {
                        GeoValue::Polygon(r) => {
                            if let Some(p) = crate::gis::validate::rings_to_geo_polygon(&r) {
                                all.push(p);
                            }
                        }
                        GeoValue::MultiPolygon(ps) => {
                            for r in ps {
                                if let Some(p) = crate::gis::validate::rings_to_geo_polygon(&r) {
                                    all.push(p);
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            let merged = union_polygons(all);
            (!merged.0.is_empty()).then(|| multipoly_to_geometry(&merged))
        }
    }
}

fn multipoly_to_geometry(mp: &GeoMultiPoly<f64>) -> Geometry {
    if mp.0.len() == 1 {
        Geometry::new(GeoValue::Polygon(geo_polygon_to_rings(&mp.0[0])))
    } else {
        Geometry::new(geo_multipolygon_to_value(mp))
    }
}

/// Local tangent-plane projection centered at `(origin_lng, origin_lat)` in meters.
struct LocalProj {
    origin_lng: f64,
    origin_lat: f64,
    m_per_deg_lng: f64,
}

impl LocalProj {
    fn new(origin_lng: f64, origin_lat: f64) -> Self {
        let m_per_deg_lng = 111_320.0 * origin_lat.to_radians().cos().abs().max(0.001);
        Self {
            origin_lng,
            origin_lat,
            m_per_deg_lng,
        }
    }

    fn to_local(&self, lng: f64, lat: f64) -> (f64, f64) {
        (
            (lng - self.origin_lng) * self.m_per_deg_lng,
            (lat - self.origin_lat) * METERS_PER_DEG_LAT,
        )
    }

    fn to_geo(&self, x: f64, y: f64) -> Coord<f64> {
        Coord {
            x: self.origin_lng + x / self.m_per_deg_lng,
            y: (self.origin_lat + y / METERS_PER_DEG_LAT).clamp(-89.9, 89.9),
        }
    }

    fn poly_to_geo(&self, p: &GeoPoly<f64>) -> GeoPoly<f64> {
        let ext = GeoLine::new(
            p.exterior()
                .0
                .iter()
                .map(|c| self.to_geo(c.x, c.y))
                .collect(),
        );
        let ints = p
            .interiors()
            .iter()
            .map(|r| GeoLine::new(r.0.iter().map(|c| self.to_geo(c.x, c.y)).collect()))
            .collect();
        GeoPoly::new(ext, ints)
    }
}

fn buffer_point(lng: f64, lat: f64, distance_meters: f64, steps: usize) -> Vec<Vec<Vec<f64>>> {
    let proj = LocalProj::new(lng, lat);
    let mut ring = Vec::with_capacity(steps + 1);
    for i in 0..steps {
        let angle = 2.0 * std::f64::consts::PI * (i as f64) / (steps as f64);
        let c = proj.to_geo(distance_meters * angle.cos(), distance_meters * angle.sin());
        ring.push(vec![c.x, c.y]);
    }
    if let Some(first) = ring.first().cloned() {
        ring.push(first);
    }
    vec![ring]
}

fn local_disk(cx: f64, cy: f64, radius: f64, steps: usize) -> GeoPoly<f64> {
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..steps {
        let angle = 2.0 * std::f64::consts::PI * (i as f64) / (steps as f64);
        pts.push(Coord {
            x: cx + radius * angle.cos(),
            y: cy + radius * angle.sin(),
        });
    }
    if let Some(first) = pts.first().copied() {
        pts.push(first);
    }
    GeoPoly::new(GeoLine::new(pts), vec![])
}

fn segment_rect(a: (f64, f64), b: (f64, f64), radius: f64) -> Option<GeoPoly<f64>> {
    let dx = b.0 - a.0;
    let dy = b.1 - a.1;
    let len = (dx * dx + dy * dy).sqrt();
    if len < 1e-9 {
        return None;
    }
    let nx = -dy / len * radius;
    let ny = dx / len * radius;
    let ring = vec![
        Coord {
            x: a.0 + nx,
            y: a.1 + ny,
        },
        Coord {
            x: b.0 + nx,
            y: b.1 + ny,
        },
        Coord {
            x: b.0 - nx,
            y: b.1 - ny,
        },
        Coord {
            x: a.0 - nx,
            y: a.1 - ny,
        },
        Coord {
            x: a.0 + nx,
            y: a.1 + ny,
        },
    ];
    Some(GeoPoly::new(GeoLine::new(ring), vec![]))
}

/// Balanced pairwise divide-and-conquer boolean union: O(N log N) instead of O(N^2).
fn union_polygons(mut polys: Vec<GeoPoly<f64>>) -> GeoMultiPoly<f64> {
    if polys.is_empty() {
        return GeoMultiPoly::new(vec![]);
    }
    let mut current: Vec<GeoMultiPoly<f64>> = polys
        .drain(..)
        .map(|p| GeoMultiPoly::new(vec![p]))
        .collect();
    while current.len() > 1 {
        let mut next = Vec::with_capacity(current.len().div_ceil(2));
        let mut iter = current.into_iter();
        while let Some(a) = iter.next() {
            if let Some(b) = iter.next() {
                next.push(a.union(&b));
            } else {
                next.push(a);
            }
        }
        current = next;
    }
    current.pop().unwrap_or_else(|| GeoMultiPoly::new(vec![]))
}

fn buffer_polyline_local(pts: &[(f64, f64)], radius: f64, steps: usize) -> GeoMultiPoly<f64> {
    let cap_steps = if pts.len() > 64 {
        steps.min(12)
    } else {
        steps.min(32)
    };
    let mut pieces = Vec::with_capacity(pts.len() * 2);
    for &(x, y) in pts {
        pieces.push(local_disk(x, y, radius, cap_steps));
    }
    for pair in pts.windows(2) {
        if let Some(rect) = segment_rect(pair[0], pair[1], radius) {
            pieces.push(rect);
        }
    }
    union_polygons(pieces)
}

fn buffer_linestring_mp(
    coords: &[Vec<f64>],
    distance_meters: f64,
    steps: usize,
) -> Option<GeoMultiPoly<f64>> {
    let valid: Vec<(f64, f64)> = coords.iter().filter_map(|c| coord_xy(c)).collect();
    if valid.is_empty() {
        return None;
    }
    if valid.len() == 1 {
        let (lng, lat) = valid[0];
        let rings = buffer_point(lng, lat, distance_meters, steps);
        let p = crate::gis::validate::rings_to_geo_polygon(&rings)?;
        return Some(GeoMultiPoly::new(vec![p]));
    }
    let avg_lng = valid.iter().map(|p| p.0).sum::<f64>() / valid.len() as f64;
    let avg_lat = valid.iter().map(|p| p.1).sum::<f64>() / valid.len() as f64;
    let proj = LocalProj::new(avg_lng, avg_lat);
    let local_pts: Vec<(f64, f64)> = valid.iter().map(|&(x, y)| proj.to_local(x, y)).collect();
    let local_mp = buffer_polyline_local(&local_pts, distance_meters, steps);
    Some(GeoMultiPoly::new(
        local_mp.0.iter().map(|p| proj.poly_to_geo(p)).collect(),
    ))
}

/// True outward Minkowski buffer for a polygon (preserving interior & shrinking holes).
fn buffer_polygon_mp(
    rings: &[Vec<Vec<f64>>],
    distance_meters: f64,
    steps: usize,
) -> Option<GeoMultiPoly<f64>> {
    let outer_raw = rings.first()?;
    let outer_valid: Vec<(f64, f64)> = outer_raw.iter().filter_map(|c| coord_xy(c)).collect();
    if outer_valid.len() < 3 {
        return None;
    }

    let avg_lng = outer_valid.iter().map(|p| p.0).sum::<f64>() / outer_valid.len() as f64;
    let avg_lat = outer_valid.iter().map(|p| p.1).sum::<f64>() / outer_valid.len() as f64;
    let proj = LocalProj::new(avg_lng, avg_lat);

    let outer_local: Vec<(f64, f64)> = outer_valid
        .iter()
        .map(|&(x, y)| proj.to_local(x, y))
        .collect();
    let mut outer_closed: Vec<Coord<f64>> =
        outer_local.iter().map(|&(x, y)| Coord { x, y }).collect();
    if outer_closed.first() != outer_closed.last() {
        outer_closed.push(outer_closed[0]);
    }

    // 1. Original filled outer polygon + Minkowski sum of its exterior boundary.
    let base_outer = GeoPoly::new(GeoLine::new(outer_closed), vec![]);
    let boundary_buf = buffer_polyline_local(&outer_local, distance_meters, steps);
    let mut buffered = GeoMultiPoly::new(vec![base_outer]).union(&boundary_buf);

    // 2. Subtract each interior hole shrunk inward by `distance_meters`
    //    (hole \ buffer(hole_boundary)). Holes smaller than 2*distance vanish cleanly!
    for hole_raw in &rings[1..] {
        let hole_valid: Vec<(f64, f64)> = hole_raw.iter().filter_map(|c| coord_xy(c)).collect();
        if hole_valid.len() < 3 {
            continue;
        }
        let hole_local: Vec<(f64, f64)> = hole_valid
            .iter()
            .map(|&(x, y)| proj.to_local(x, y))
            .collect();
        let mut hole_closed: Vec<Coord<f64>> =
            hole_local.iter().map(|&(x, y)| Coord { x, y }).collect();
        if hole_closed.first() != hole_closed.last() {
            hole_closed.push(hole_closed[0]);
        }
        let hole_poly = GeoMultiPoly::new(vec![GeoPoly::new(GeoLine::new(hole_closed), vec![])]);
        let hole_edge_buf = buffer_polyline_local(&hole_local, distance_meters, steps);
        let remaining_hole = hole_poly.difference(&hole_edge_buf);
        if !remaining_hole.0.is_empty() {
            buffered = buffered.difference(&remaining_hole);
        }
    }

    Some(GeoMultiPoly::new(
        buffered.0.iter().map(|p| proj.poly_to_geo(p)).collect(),
    ))
}
