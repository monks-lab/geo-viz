//! Topology rules engine accelerated by R-tree spatial indexing and true
//! WGS84 geodesic overlap areas.
//!
//! Rules:
//! - `must_not_overlap` (polygon): geodesic intersection area > 1 m² flags a violation.
//! - `must_not_have_dangles` (line): free endpoints not shared with any other endpoint.
//! - `must_be_covered_by` (point/line/polygon): ALL vertices / entire geometry
//!   must be covered by the union of covering polygons (`.all()`, fixing v3's `.any()`).

use crate::gis::overlay::cascaded_union;
use crate::gis::validate::{
    coord_xy, extract_valid_coords_value, geo_multipolygon_to_value, rings_to_geo_polygon,
    IndexedBox,
};
use geo::{
    BooleanOps, BoundingRect, GeodesicArea, Intersects, MultiPolygon as GeoMultiPoly,
    Point as GeoPoint, Polygon as GeoPolygon,
};
use geojson::{Feature, FeatureCollection, Value as GeoValue};
use rstar::{RTree, AABB};
use serde_json::{json, Map, Value as JsonValue};

fn polygons_of(fc: &FeatureCollection) -> Vec<(usize, GeoPolygon<f64>)> {
    let mut out = Vec::new();
    for (idx, f) in fc.features.iter().enumerate() {
        let Some(g) = &f.geometry else { continue };
        match &g.value {
            GeoValue::Polygon(rings) => {
                if let Some(p) = rings_to_geo_polygon(rings) {
                    out.push((idx, p));
                }
            }
            GeoValue::MultiPolygon(polys) => {
                for rings in polys {
                    if let Some(p) = rings_to_geo_polygon(rings) {
                        out.push((idx, p));
                    }
                }
            }
            _ => {}
        }
    }
    out
}

fn suggested_fix(kind: &str) -> &'static str {
    match kind {
        "must_not_overlap" => "merge intersecting polygons or subtract the overlap",
        "must_not_have_dangles" => {
            "trim the dangling segment or snap the endpoint to the nearest edge"
        }
        "must_be_covered_by" => {
            "move the feature inside the covering polygon or extend the boundary"
        }
        _ => "inspect manually",
    }
}

fn violation(
    kind: &str,
    feature_idx: usize,
    detail: JsonValue,
    geometry: Option<GeoValue>,
) -> Feature {
    let mut props = Map::new();
    props.insert("violation".into(), json!(kind));
    props.insert("feature_index".into(), json!(feature_idx));
    props.insert("detail".into(), detail);
    props.insert("suggested_fix".into(), json!(suggested_fix(kind)));
    Feature {
        bbox: None,
        geometry: geometry.map(geojson::Geometry::new),
        id: None,
        properties: Some(props),
        foreign_members: None,
    }
}

/// Validate a collection against a topology rule; `cover_fc` is the covering
/// layer for `must_be_covered_by`.
pub fn validate_topology(
    fc: &FeatureCollection,
    rule: &str,
    cover_fc: Option<&FeatureCollection>,
) -> Result<(FeatureCollection, JsonValue), String> {
    match rule.trim().to_ascii_lowercase().as_str() {
        "must_not_overlap" => check_overlaps(fc),
        "must_not_have_dangles" => check_dangles(fc),
        "must_be_covered_by" => {
            let cover = cover_fc.ok_or("must_be_covered_by requires a covering polygon layer")?;
            check_covered_by(fc, cover)
        }
        other => Err(format!("unknown topology rule '{other}'")),
    }
}

fn check_overlaps(fc: &FeatureCollection) -> Result<(FeatureCollection, JsonValue), String> {
    let polys = polygons_of(fc);
    if polys.len() < 2 {
        return Err("must_not_overlap needs at least two polygons".into());
    }

    // Spatial index over polygon bounding boxes -> O(N log N) candidate pairs.
    let tree: RTree<IndexedBox> = RTree::bulk_load(
        polys
            .iter()
            .enumerate()
            .filter_map(|(i, (_, p))| {
                let r = p.bounding_rect()?;
                Some(IndexedBox::from_corners(
                    [r.min().x, r.min().y],
                    [r.max().x, r.max().y],
                    i,
                ))
            })
            .collect(),
    );

    let mut violations = Vec::new();
    for (i, (feat_i, poly_i)) in polys.iter().enumerate() {
        let Some(rect) = poly_i.bounding_rect() else {
            continue;
        };
        let env = AABB::from_corners([rect.min().x, rect.min().y], [rect.max().x, rect.max().y]);
        for cand in tree.locate_in_envelope_intersecting(env) {
            let j = cand.index;
            if j <= i {
                continue;
            }
            let (feat_j, poly_j) = &polys[j];
            let intersection = poly_i.intersection(poly_j);
            if intersection.0.is_empty() {
                continue;
            }
            // True WGS84 geodesic overlap area accounting for cos(lat) and interior holes.
            let area_m2 = intersection.geodesic_area_unsigned();
            if area_m2 > 1.0 {
                let geom = if intersection.0.len() == 1 {
                    GeoValue::Polygon(crate::gis::validate::geo_polygon_to_rings(
                        &intersection.0[0],
                    ))
                } else {
                    geo_multipolygon_to_value(&intersection)
                };
                violations.push(violation(
                    "must_not_overlap",
                    *feat_i,
                    json!({
                        "with_feature_index": *feat_j,
                        "overlap_area_m2": (area_m2 * 100.0).round() / 100.0
                    }),
                    Some(geom),
                ));
            }
        }
    }

    let count = violations.len();
    Ok((
        FeatureCollection {
            bbox: None,
            features: violations,
            foreign_members: None,
        },
        json!({
            "rule": "must_not_overlap",
            "polygons_checked": polys.len(),
            "violations": count,
            "valid": count == 0
        }),
    ))
}

fn check_dangles(fc: &FeatureCollection) -> Result<(FeatureCollection, JsonValue), String> {
    type EndpointKey = (i64, i64);
    type EndpointRecord = (EndpointKey, (f64, f64), usize);
    let mut endpoint_counts: std::collections::HashMap<EndpointKey, usize> =
        std::collections::HashMap::new();
    let mut endpoints: Vec<EndpointRecord> = Vec::new();

    for (idx, f) in fc.features.iter().enumerate() {
        let Some(g) = &f.geometry else { continue };
        let lines: Vec<&Vec<Vec<f64>>> = match &g.value {
            GeoValue::LineString(ls) => vec![ls],
            GeoValue::MultiLineString(lss) => lss.iter().collect(),
            _ => continue,
        };
        for ls in lines {
            if ls.len() < 2 {
                continue;
            }
            for end in [ls.first(), ls.last()].into_iter().flatten() {
                let Some((lng, lat)) = coord_xy(end) else {
                    continue;
                };
                let key = ((lng * 1e7).round() as i64, (lat * 1e7).round() as i64);
                *endpoint_counts.entry(key).or_insert(0) += 1;
                endpoints.push((key, (lng, lat), idx));
            }
        }
    }
    if endpoints.is_empty() {
        return Err("no line geometry to inspect".into());
    }

    let mut violations = Vec::new();
    for (key, (lng, lat), idx) in &endpoints {
        if endpoint_counts[key] > 1 {
            continue;
        }
        violations.push(violation(
            "must_not_have_dangles",
            *idx,
            json!({ "endpoint": [lng, lat] }),
            Some(GeoValue::Point(vec![*lng, *lat])),
        ));
    }
    let count = violations.len();
    Ok((
        FeatureCollection {
            bbox: None,
            features: violations,
            foreign_members: None,
        },
        json!({
            "rule": "must_not_have_dangles",
            "endpoints_checked": endpoints.len(),
            "violations": count,
            "valid": count == 0
        }),
    ))
}

fn check_covered_by(
    fc: &FeatureCollection,
    cover: &FeatureCollection,
) -> Result<(FeatureCollection, JsonValue), String> {
    let cover_polys: Vec<GeoPolygon<f64>> =
        polygons_of(cover).into_iter().map(|(_, p)| p).collect();
    if cover_polys.is_empty() {
        return Err("covering layer contains no polygon geometry".into());
    }
    // Union all covering polygons so features spanning two adjacent cover tiles pass cleanly.
    let cover_union: GeoMultiPoly<f64> = cascaded_union(cover_polys);

    let mut violations = Vec::new();
    for (idx, f) in fc.features.iter().enumerate() {
        let Some(g) = &f.geometry else { continue };

        match &g.value {
            GeoValue::Polygon(rings) => {
                if let Some(poly) = rings_to_geo_polygon(rings) {
                    let uncovered = GeoMultiPoly::new(vec![poly]).difference(&cover_union);
                    if uncovered.geodesic_area_unsigned() > 1.0 {
                        let geom = geo_multipolygon_to_value(&uncovered);
                        violations.push(violation(
                            "must_be_covered_by",
                            idx,
                            json!({ "uncovered_area_m2": (uncovered.geodesic_area_unsigned() * 100.0).round() / 100.0 }),
                            Some(geom),
                        ));
                    }
                }
            }
            GeoValue::MultiPolygon(polys) => {
                let geo_polys: Vec<GeoPolygon<f64>> = polys
                    .iter()
                    .filter_map(|r| rings_to_geo_polygon(r))
                    .collect();
                if !geo_polys.is_empty() {
                    let uncovered = GeoMultiPoly::new(geo_polys).difference(&cover_union);
                    if uncovered.geodesic_area_unsigned() > 1.0 {
                        violations.push(violation(
                            "must_be_covered_by",
                            idx,
                            json!({ "uncovered_area_m2": (uncovered.geodesic_area_unsigned() * 100.0).round() / 100.0 }),
                            Some(geo_multipolygon_to_value(&uncovered)),
                        ));
                    }
                }
            }
            _ => {
                let mut pts: Vec<(f64, f64)> = Vec::new();
                extract_valid_coords_value(&g.value, &mut pts);
                if pts.is_empty() {
                    continue;
                }
                // ALL vertices must be covered (fixes v3's inverted `.any()` bug).
                let first_uncovered = pts
                    .iter()
                    .find(|&&(x, y)| !cover_union.intersects(&GeoPoint::new(x, y)));
                if let Some(&(ux, uy)) = first_uncovered {
                    violations.push(violation(
                        "must_be_covered_by",
                        idx,
                        json!({ "uncovered_point": [ux, uy] }),
                        Some(GeoValue::Point(vec![ux, uy])),
                    ));
                }
            }
        }
    }

    let count = violations.len();
    Ok((
        FeatureCollection {
            bbox: None,
            features: violations,
            foreign_members: None,
        },
        json!({
            "rule": "must_be_covered_by",
            "features_checked": fc.features.len(),
            "violations": count,
            "valid": count == 0
        }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fc_from(geoms: Vec<GeoValue>) -> FeatureCollection {
        FeatureCollection {
            bbox: None,
            features: geoms
                .into_iter()
                .map(|g| Feature {
                    bbox: None,
                    geometry: Some(geojson::Geometry::new(g)),
                    id: None,
                    properties: None,
                    foreign_members: None,
                })
                .collect(),
            foreign_members: None,
        }
    }

    #[test]
    fn test_overlap_detection() {
        let a = GeoValue::Polygon(vec![vec![
            vec![0.0, 0.0],
            vec![2.0, 0.0],
            vec![2.0, 2.0],
            vec![0.0, 2.0],
            vec![0.0, 0.0],
        ]]);
        let b = GeoValue::Polygon(vec![vec![
            vec![1.0, 1.0],
            vec![3.0, 1.0],
            vec![3.0, 3.0],
            vec![1.0, 3.0],
            vec![1.0, 1.0],
        ]]);
        let fc = fc_from(vec![a, b]);
        let (out, summary) = validate_topology(&fc, "must_not_overlap", None).unwrap();
        assert_eq!(summary["violations"], 1);
        assert_eq!(
            out.features[0].properties.as_ref().unwrap()["detail"]["with_feature_index"],
            1
        );
    }

    #[test]
    fn test_no_overlap_when_adjacent() {
        let a = GeoValue::Polygon(vec![vec![
            vec![0.0, 0.0],
            vec![1.0, 0.0],
            vec![1.0, 1.0],
            vec![0.0, 1.0],
            vec![0.0, 0.0],
        ]]);
        let b = GeoValue::Polygon(vec![vec![
            vec![1.0, 0.0],
            vec![2.0, 0.0],
            vec![2.0, 1.0],
            vec![1.0, 1.0],
            vec![1.0, 0.0],
        ]]);
        let (_, summary) =
            validate_topology(&fc_from(vec![a, b]), "must_not_overlap", None).unwrap();
        assert_eq!(summary["violations"], 0);
        assert_eq!(summary["valid"], true);
    }

    #[test]
    fn test_dangle_detection() {
        let l1 = GeoValue::LineString(vec![vec![0.0, 0.0], vec![1.0, 0.0]]);
        let l2 = GeoValue::LineString(vec![vec![1.0, 0.0], vec![2.0, 0.0]]);
        let l3 = GeoValue::LineString(vec![vec![2.0, 0.0], vec![3.0, 3.0]]);
        let (out, summary) =
            validate_topology(&fc_from(vec![l1, l2, l3]), "must_not_have_dangles", None).unwrap();
        assert_eq!(summary["violations"], 2);
        assert_eq!(
            out.features[1].properties.as_ref().unwrap()["feature_index"],
            2
        );
    }

    #[test]
    fn test_covered_by_flags_partial_outside() {
        let cover = GeoValue::Polygon(vec![vec![
            vec![0.0, 0.0],
            vec![4.0, 0.0],
            vec![4.0, 4.0],
            vec![0.0, 4.0],
            vec![0.0, 0.0],
        ]]);
        let inside = GeoValue::Point(vec![1.0, 1.0]);
        let outside = GeoValue::Point(vec![9.0, 9.0]);
        let partial_line = GeoValue::LineString(vec![vec![1.0, 1.0], vec![10.0, 1.0]]);
        let (out, summary) = validate_topology(
            &fc_from(vec![inside, outside, partial_line]),
            "must_be_covered_by",
            Some(&fc_from(vec![cover])),
        )
        .unwrap();
        assert_eq!(summary["violations"], 2);
        assert_eq!(
            out.features[0].properties.as_ref().unwrap()["feature_index"],
            1
        );
        assert_eq!(
            out.features[1].properties.as_ref().unwrap()["feature_index"],
            2
        );
    }
}
