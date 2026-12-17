use crate::gis::validate::{coords_bbox, extract_valid_coords, rings_to_geo_polygon, IndexedBox};
use geo::{BoundingRect, Contains, Point as GeoPoint, Polygon as GeoPoly};
use geojson::{Feature, FeatureCollection, Geometry, Value as GeoValue};
use rand::Rng;
use rstar::{RTree, AABB};
use serde_json::Map;

pub fn generate_random_points(
    fc: &FeatureCollection,
    count: usize,
    restrict_to_polygons: bool,
) -> Result<(FeatureCollection, serde_json::Value), String> {
    let count = count.clamp(1, 10_000);
    let mut all_coords = Vec::new();
    let mut polygons: Vec<GeoPoly<f64>> = Vec::new();

    for f in &fc.features {
        if let Some(ref geom) = f.geometry {
            extract_valid_coords(geom, &mut all_coords);
            match &geom.value {
                GeoValue::Polygon(rings) => {
                    if let Some(p) = rings_to_geo_polygon(rings) {
                        polygons.push(p);
                    }
                }
                GeoValue::MultiPolygon(polys) => {
                    for rings in polys {
                        if let Some(p) = rings_to_geo_polygon(rings) {
                            polygons.push(p);
                        }
                    }
                }
                _ => {}
            }
        }
    }

    let [min_x, min_y, max_x, max_y] =
        coords_bbox(&all_coords).ok_or("Cannot determine finite bounds from dataset")?;

    // Index polygons by bounding box for fast point-in-polygon rejection sampling.
    let poly_tree: RTree<IndexedBox> = RTree::bulk_load(
        polygons
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                let r = p.bounding_rect()?;
                Some(IndexedBox::from_corners(
                    [r.min().x, r.min().y],
                    [r.max().x, r.max().y],
                    i,
                ))
            })
            .collect(),
    );

    let mut rng = rand::rng();
    let mut generated_features = Vec::with_capacity(count);
    let max_attempts = count.saturating_mul(50);
    let mut attempts = 0usize;

    while generated_features.len() < count && attempts < max_attempts {
        attempts += 1;
        let rx = if (max_x - min_x).abs() < f64::EPSILON {
            min_x
        } else {
            rng.random_range(min_x..=max_x)
        };
        let ry = if (max_y - min_y).abs() < f64::EPSILON {
            min_y
        } else {
            rng.random_range(min_y..=max_y)
        };

        if restrict_to_polygons && !polygons.is_empty() {
            let pt = GeoPoint::new(rx, ry);
            let env = AABB::from_point([rx, ry]);
            let inside = poly_tree
                .locate_in_envelope_intersecting(env)
                .any(|entry| polygons[entry.index].contains(&pt));
            if !inside {
                continue;
            }
        }

        let mut props = Map::new();
        props.insert(
            "point_id".to_string(),
            serde_json::json!(generated_features.len() + 1),
        );
        props.insert(
            "lng".to_string(),
            serde_json::json!((rx * 100_000.0).round() / 100_000.0),
        );
        props.insert(
            "lat".to_string(),
            serde_json::json!((ry * 100_000.0).round() / 100_000.0),
        );
        let weight: f64 = rng.random_range(10.0..100.0);
        props.insert(
            "sample_weight".to_string(),
            serde_json::json!((weight * 10.0).round() / 10.0),
        );

        generated_features.push(Feature {
            bbox: None,
            geometry: Some(Geometry::new(GeoValue::Point(vec![rx, ry]))),
            id: None,
            properties: Some(props),
            foreign_members: None,
        });
    }

    let out_fc = FeatureCollection {
        bbox: None,
        features: generated_features,
        foreign_members: None,
    };

    let summary = serde_json::json!({
        "requested_count": count,
        "generated_count": out_fc.features.len(),
        "restricted_to_polygons": restrict_to_polygons,
        "attempts": attempts
    });

    Ok((out_fc, summary))
}
