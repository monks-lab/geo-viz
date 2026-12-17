//! Spatial query & attribute filter using true `geo` topological predicates
//! across ALL GeoJSON geometry types (`intersects`, `within`, `contains`,
//! `disjoint`, `none`).

use crate::gis::validate::{coord_xy, geojson_to_geo, IndexedBox};
use geo::{BoundingRect, Contains, Geometry as GeoGeom, Intersects, Within};
use geojson::{Feature, FeatureCollection};
use rstar::{RTree, AABB};
use serde_json::Value as JsonValue;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Relation {
    Intersects,
    Within,
    Contains,
    Disjoint,
    None,
}

impl Relation {
    fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "intersects" | "overlaps" => Ok(Self::Intersects),
            "within" | "within_polygons" | "inside" => Ok(Self::Within),
            "contains" => Ok(Self::Contains),
            "disjoint" | "outside" => Ok(Self::Disjoint),
            "none" | "" => Ok(Self::None),
            other => Err(format!(
                "unknown spatial_relation '{other}' (expected intersects, within, contains, disjoint, or none)"
            )),
        }
    }

    fn as_str(self) -> &'static str {
        match self {
            Self::Intersects => "intersects",
            Self::Within => "within",
            Self::Contains => "contains",
            Self::Disjoint => "disjoint",
            Self::None => "none",
        }
    }
}

pub fn execute_spatial_query(
    source_fc: &FeatureCollection,
    filter_fc: Option<&FeatureCollection>,
    spatial_relation: &str,
    attribute_field: Option<&str>,
    attribute_op: Option<&str>,
    attribute_val: Option<&str>,
) -> Result<(FeatureCollection, serde_json::Value), String> {
    let relation = Relation::parse(spatial_relation)?;

    let filter_geoms: Vec<GeoGeom<f64>> = filter_fc
        .map(|ffc| {
            ffc.features
                .iter()
                .filter_map(|f| f.geometry.as_ref().and_then(geojson_to_geo))
                .collect()
        })
        .unwrap_or_default();

    // Index filter geometries by bounding box for fast pre-filtering.
    let filter_tree: RTree<IndexedBox> = RTree::bulk_load(
        filter_geoms
            .iter()
            .enumerate()
            .filter_map(|(i, g)| {
                let r = g.bounding_rect()?;
                Some(IndexedBox::from_corners(
                    [r.min().x, r.min().y],
                    [r.max().x, r.max().y],
                    i,
                ))
            })
            .collect(),
    );

    let mut matched_features = Vec::new();

    for feature in &source_fc.features {
        // 1. Attribute filter
        let attr_match = if let (Some(field), Some(op), Some(val_str)) =
            (attribute_field, attribute_op, attribute_val)
        {
            if field.trim().is_empty() {
                true
            } else {
                check_attribute_match(feature, field, op, val_str)
            }
        } else {
            true
        };

        if !attr_match {
            continue;
        }

        // 2. Spatial predicate filter
        let spatial_match = if relation == Relation::None || filter_geoms.is_empty() {
            true
        } else if let Some(src_geom) = feature.geometry.as_ref().and_then(geojson_to_geo) {
            eval_spatial_relation(&src_geom, &filter_geoms, &filter_tree, relation)
        } else {
            false
        };

        if spatial_match {
            matched_features.push(feature.clone());
        }
    }

    let out_fc = FeatureCollection {
        bbox: None,
        features: matched_features,
        foreign_members: None,
    };

    let input_count = source_fc.features.len();
    let matched_count = out_fc.features.len();
    let match_rate = if input_count > 0 {
        (matched_count as f64 / input_count as f64 * 1000.0).round() / 10.0
    } else {
        0.0
    };
    let summary = serde_json::json!({
        "input_features": input_count,
        "matched_features": matched_count,
        "match_rate_percent": match_rate,
        "spatial_relation": relation.as_str(),
        "attribute_condition": format!(
            "{} {} {}",
            attribute_field.unwrap_or(""),
            attribute_op.unwrap_or(""),
            attribute_val.unwrap_or("")
        )
    });

    Ok((out_fc, summary))
}

fn eval_spatial_relation(
    src: &GeoGeom<f64>,
    filters: &[GeoGeom<f64>],
    tree: &RTree<IndexedBox>,
    relation: Relation,
) -> bool {
    let Some(rect) = src.bounding_rect() else {
        return false;
    };
    let env = AABB::from_corners([rect.min().x, rect.min().y], [rect.max().x, rect.max().y]);

    match relation {
        Relation::None => true,
        Relation::Intersects => tree
            .locate_in_envelope_intersecting(env)
            .any(|cand| src.intersects(&filters[cand.index])),
        Relation::Within => tree
            .locate_in_envelope_intersecting(env)
            .any(|cand| src.is_within(&filters[cand.index])),
        Relation::Contains => tree
            .locate_in_envelope_intersecting(env)
            .any(|cand| src.contains(&filters[cand.index])),
        Relation::Disjoint => !tree
            .locate_in_envelope_intersecting(env)
            .any(|cand| src.intersects(&filters[cand.index])),
    }
}

fn check_attribute_match(f: &Feature, field: &str, op: &str, target_val: &str) -> bool {
    let Some(props) = &f.properties else {
        return false;
    };
    let Some(actual_val) = props.get(field) else {
        return false;
    };

    match actual_val {
        JsonValue::Number(n) => {
            if let (Some(num_actual), Ok(num_target)) =
                (n.as_f64(), target_val.trim().parse::<f64>())
            {
                if !num_actual.is_finite() || !num_target.is_finite() {
                    return false;
                }
                match op {
                    "=" | "==" => (num_actual - num_target).abs() < 1e-9,
                    "!=" => (num_actual - num_target).abs() >= 1e-9,
                    ">" => num_actual > num_target,
                    ">=" => num_actual >= num_target,
                    "<" => num_actual < num_target,
                    "<=" => num_actual <= num_target,
                    _ => false,
                }
            } else {
                false
            }
        }
        JsonValue::String(s) => {
            let s_lower = s.to_lowercase();
            let t_lower = target_val.to_lowercase();
            match op {
                "=" | "==" => s_lower == t_lower,
                "!=" => s_lower != t_lower,
                "contains" => s_lower.contains(&t_lower),
                "starts_with" => s_lower.starts_with(&t_lower),
                "ends_with" => s_lower.ends_with(&t_lower),
                ">" => s_lower > t_lower,
                ">=" => s_lower >= t_lower,
                "<" => s_lower < t_lower,
                "<=" => s_lower <= t_lower,
                _ => false,
            }
        }
        JsonValue::Bool(b) => {
            let t_bool = target_val.eq_ignore_ascii_case("true") || target_val == "1";
            match op {
                "=" | "==" => *b == t_bool,
                "!=" => *b != t_bool,
                _ => false,
            }
        }
        JsonValue::Null => match op {
            "=" | "==" => target_val.eq_ignore_ascii_case("null") || target_val.is_empty(),
            "!=" => !target_val.eq_ignore_ascii_case("null") && !target_val.is_empty(),
            _ => false,
        },
        _ => false,
    }
}

/// Panic-safe ray-casting point-in-ring test (kept public for compatibility).
pub fn point_in_polygon_ring(pt: &[f64], ring: &[Vec<f64>]) -> bool {
    let n = ring.len();
    if n < 3 {
        return false;
    }
    let Some((x, y)) = coord_xy(pt) else {
        return false;
    };
    let mut inside = false;
    let mut j = n - 1;
    for i in 0..n {
        let (Some((xi, yi)), Some((xj, yj))) = (coord_xy(&ring[i]), coord_xy(&ring[j])) else {
            j = i;
            continue;
        };
        let intersect = ((yi > y) != (yj > y)) && (x < (xj - xi) * (y - yi) / (yj - yi) + xi);
        if intersect {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// Panic-safe point-in-polygon (outer ring minus interior holes).
pub fn point_in_polygon(pt: &[f64], rings: &[Vec<Vec<f64>>]) -> bool {
    if rings.is_empty() {
        return false;
    }
    if !point_in_polygon_ring(pt, &rings[0]) {
        return false;
    }
    for hole in &rings[1..] {
        if point_in_polygon_ring(pt, hole) {
            return false;
        }
    }
    true
}
