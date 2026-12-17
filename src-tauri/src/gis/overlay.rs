//! Overlay geoprocessing: intersection, union, difference, symmetric difference
//! (`xor`), true line/polygon clip, and cascaded O(N log N) dissolve.

use crate::gis::validate::{
    coord_xy, geo_multipolygon_to_value, ring_to_geo_linestring, rings_to_geo_polygon,
};
use geo::{
    BooleanOps, Intersects, LineString as GeoLineString, MultiLineString as GeoMultiLine,
    MultiPolygon, Point as GeoPoint, Polygon as GeoPolygon,
};
use geojson::{Feature, FeatureCollection, Geometry, Value as GeoValue};
use serde_json::{Map, Value as JsonValue};

pub const OPERATIONS: [&str; 3] = ["intersection", "difference", "symmetric_difference"];

/// Balanced divide-and-conquer unary union: O(N log N) and guaranteed to merge
/// all touching/overlapping polygons without early-stopping bugs.
pub fn cascaded_union(polys: Vec<GeoPolygon<f64>>) -> MultiPolygon<f64> {
    if polys.is_empty() {
        return MultiPolygon::new(vec![]);
    }
    let mut current: Vec<MultiPolygon<f64>> = polys
        .into_iter()
        .map(|p| MultiPolygon::new(vec![p]))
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
    current.pop().unwrap_or_else(|| MultiPolygon::new(vec![]))
}

/// Pairwise overlay of two collections: every input polygon is combined with
/// the properly unioned mask of the overlay layer.
pub fn run_overlay(
    fc: &FeatureCollection,
    overlay_fc: &FeatureCollection,
    operation: &str,
) -> Result<(FeatureCollection, JsonValue), String> {
    let op = match operation.trim().to_ascii_lowercase().as_str() {
        "intersection" => Op::Intersection,
        "difference" => Op::Difference,
        "symmetric_difference" | "sym_difference" | "xor" => Op::SymmetricDifference,
        other => return Err(format!("unknown overlay operation '{other}'")),
    };

    let mask = collect_unioned_polygons(overlay_fc);
    if mask.0.is_empty() {
        return Err("overlay layer contains no polygon geometry".into());
    }

    let mut out = Vec::new();
    for feature in &fc.features {
        let Some(geometry) = &feature.geometry else {
            continue;
        };
        let Some(subject) = to_multipolygon(geometry) else {
            continue;
        };

        let result = match op {
            Op::Intersection => subject.intersection(&mask),
            Op::Difference => subject.difference(&mask),
            Op::SymmetricDifference => subject.xor(&mask),
        };

        if result.0.is_empty() {
            continue;
        }

        let mut props = feature.properties.clone().unwrap_or_default();
        props.insert(
            "overlay_op".into(),
            JsonValue::String(operation.to_string()),
        );
        out.push(feature_with_multipolygon(&result, props));
    }

    let out_fc = FeatureCollection {
        bbox: None,
        features: out,
        foreign_members: None,
    };
    let output_area_sqkm = crate::gis::metrics::collection_spherical_area_sqkm(&out_fc);
    let summary = serde_json::json!({
        "operation": operation,
        "input_features": fc.features.len(),
        "output_features": out_fc.features.len(),
        "output_area_sqkm": output_area_sqkm
    });
    Ok((out_fc, summary))
}

/// Clip: keep exact geometric parts inside the unioned polygon mask for
/// Polygons (boolean intersection), LineStrings (true `BooleanOps::clip`),
/// and Points (`Intersects`).
pub fn run_clip(
    fc: &FeatureCollection,
    mask_fc: &FeatureCollection,
) -> Result<(FeatureCollection, JsonValue), String> {
    let mask = collect_unioned_polygons(mask_fc);
    if mask.0.is_empty() {
        return Err("clip boundary contains no polygon geometry".into());
    }

    let mut out = Vec::new();
    for feature in &fc.features {
        let Some(geometry) = &feature.geometry else {
            continue;
        };
        let props = feature.properties.clone().unwrap_or_default();

        match &geometry.value {
            GeoValue::Polygon(_) | GeoValue::MultiPolygon(_) => {
                let Some(subject) = to_multipolygon(geometry) else {
                    continue;
                };
                let clipped = subject.intersection(&mask);
                if clipped.0.is_empty() {
                    continue;
                }
                out.push(feature_with_multipolygon(&clipped, props));
            }
            GeoValue::LineString(coords) => {
                let ls = ring_to_geo_linestring(coords);
                if ls.0.len() < 2 {
                    continue;
                }
                let clipped = mask.clip(&GeoMultiLine::new(vec![ls]), false);
                if clipped.0.is_empty() {
                    continue;
                }
                out.push(feature_with_multilinestring(&clipped, props));
            }
            GeoValue::MultiLineString(lines) => {
                let geo_lines: Vec<GeoLineString<f64>> = lines
                    .iter()
                    .map(|l| ring_to_geo_linestring(l))
                    .filter(|ls| ls.0.len() >= 2)
                    .collect();
                if geo_lines.is_empty() {
                    continue;
                }
                let clipped = mask.clip(&GeoMultiLine::new(geo_lines), false);
                if clipped.0.is_empty() {
                    continue;
                }
                out.push(feature_with_multilinestring(&clipped, props));
            }
            GeoValue::Point(c) => {
                if let Some((x, y)) = coord_xy(c) {
                    if mask.intersects(&GeoPoint::new(x, y)) {
                        out.push(feature.clone());
                    }
                }
            }
            GeoValue::MultiPoint(pts) => {
                let kept: Vec<Vec<f64>> = pts
                    .iter()
                    .filter_map(|c| {
                        let (x, y) = coord_xy(c)?;
                        mask.intersects(&GeoPoint::new(x, y)).then(|| vec![x, y])
                    })
                    .collect();
                if !kept.is_empty() {
                    out.push(Feature {
                        bbox: None,
                        geometry: Some(Geometry::new(GeoValue::MultiPoint(kept))),
                        id: feature.id.clone(),
                        properties: Some(props),
                        foreign_members: None,
                    });
                }
            }
            GeoValue::GeometryCollection(_) => {
                if let Some(g) = crate::gis::validate::geojson_to_geo(geometry) {
                    if mask.intersects(&g) {
                        out.push(feature.clone());
                    }
                }
            }
        }
    }

    let out_fc = FeatureCollection {
        bbox: None,
        features: out,
        foreign_members: None,
    };
    let clipped_area_sqkm = crate::gis::metrics::collection_spherical_area_sqkm(&out_fc);
    let summary = serde_json::json!({
        "operation": "clip",
        "input_features": fc.features.len(),
        "clipped_features": out_fc.features.len(),
        "clipped_area_sqkm": clipped_area_sqkm
    });
    Ok((out_fc, summary))
}

/// Union/Dissolve: merge all polygons into their minimal coverage (globally or
/// grouped by an attribute field) using O(N log N) cascaded union.
pub fn run_dissolve(
    fc: &FeatureCollection,
    group_field: Option<&str>,
) -> Result<(FeatureCollection, JsonValue), String> {
    let mut groups: Vec<(Option<JsonValue>, Vec<GeoPolygon<f64>>)> = Vec::new();

    for feature in &fc.features {
        let Some(geometry) = &feature.geometry else {
            continue;
        };
        let Some(mp) = to_multipolygon(geometry) else {
            continue;
        };

        let key = group_field.and_then(|field| {
            feature
                .properties
                .as_ref()
                .and_then(|p| p.get(field))
                .cloned()
        });

        match groups.iter_mut().find(|(k, _)| *k == key) {
            Some((_, polys)) => polys.extend(mp),
            None => groups.push((key, mp.0)),
        }
    }

    let mut out = Vec::new();
    for (key, polys) in groups {
        if polys.is_empty() {
            continue;
        }
        let dissolved = cascaded_union(polys);
        if dissolved.0.is_empty() {
            continue;
        }

        let mut props = Map::new();
        if let (Some(field), Some(value)) = (group_field, key) {
            props.insert(field.to_string(), value);
        }
        props.insert("dissolved_parts".into(), JsonValue::from(dissolved.0.len()));
        out.push(feature_with_multipolygon(&dissolved, props));
    }

    if out.is_empty() {
        return Err("no polygon geometry available to dissolve".into());
    }

    let out_fc = FeatureCollection {
        bbox: None,
        features: out,
        foreign_members: None,
    };
    let merged_area_sqkm = crate::gis::metrics::collection_spherical_area_sqkm(&out_fc);
    let reduction_percent = if fc.features.is_empty() {
        0.0
    } else {
        (fc.features.len().saturating_sub(out_fc.features.len()) as f64 / fc.features.len() as f64
            * 1000.0)
            .round()
            / 10.0
    };
    let summary = serde_json::json!({
        "group_field": group_field,
        "input_features": fc.features.len(),
        "output_groups": out_fc.features.len(),
        "feature_reduction_percent": reduction_percent,
        "merged_area_sqkm": merged_area_sqkm
    });
    Ok((out_fc, summary))
}

enum Op {
    Intersection,
    Difference,
    SymmetricDifference,
}

fn collect_unioned_polygons(fc: &FeatureCollection) -> MultiPolygon<f64> {
    let mut polys = Vec::new();
    for feature in &fc.features {
        if let Some(g) = &feature.geometry {
            if let Some(mp) = to_multipolygon(g) {
                polys.extend(mp.0);
            }
        }
    }
    cascaded_union(polys)
}

fn to_multipolygon(g: &Geometry) -> Option<MultiPolygon<f64>> {
    match &g.value {
        GeoValue::Polygon(rings) => rings_to_geo_polygon(rings).map(|p| MultiPolygon::new(vec![p])),
        GeoValue::MultiPolygon(all) => {
            let polys: Vec<GeoPolygon<f64>> =
                all.iter().filter_map(|r| rings_to_geo_polygon(r)).collect();
            (!polys.is_empty()).then(|| MultiPolygon::new(polys))
        }
        _ => None,
    }
}

fn feature_with_multipolygon(mp: &MultiPolygon<f64>, props: Map<String, JsonValue>) -> Feature {
    Feature {
        bbox: None,
        geometry: Some(Geometry::new(geo_multipolygon_to_value(mp))),
        id: None,
        properties: Some(props),
        foreign_members: None,
    }
}

fn feature_with_multilinestring(mls: &GeoMultiLine<f64>, props: Map<String, JsonValue>) -> Feature {
    let lines: Vec<Vec<Vec<f64>>> = mls
        .0
        .iter()
        .map(|l| l.0.iter().map(|c| vec![c.x, c.y]).collect())
        .collect();
    let value = if lines.len() == 1 {
        GeoValue::LineString(lines.into_iter().next().unwrap())
    } else {
        GeoValue::MultiLineString(lines)
    };
    Feature {
        bbox: None,
        geometry: Some(Geometry::new(value)),
        id: None,
        properties: Some(props),
        foreign_members: None,
    }
}
