//! R-tree spatial index search: k-nearest features and within-radius queries.

use crate::gis::centroid::compute_geom_centroid;
use crate::gis::metrics::haversine_distance;
use crate::gis::validate::{validate_finite, validate_positive_finite};
use crate::models::{SpatialSearchMatch, SpatialSearchResult};
use geojson::FeatureCollection;
use rstar::{primitives::GeomWithData, RTree, AABB};

/// Find the `k` nearest features to `(lng, lat)` using an R-tree backed by
/// exact haversine distance ranking.
pub fn query_nearest_features(
    fc: &FeatureCollection,
    lng: f64,
    lat: f64,
    k: usize,
) -> Result<SpatialSearchResult, String> {
    validate_finite(lng, "lng")?;
    validate_finite(lat, "lat")?;
    let k = k.clamp(1, 200);

    let items = index_features(fc);
    if items.is_empty() {
        return Ok(SpatialSearchResult { matches: vec![] });
    }
    let tree = RTree::bulk_load(items);

    let mut candidates: Vec<(usize, [f64; 2], f64)> = tree
        .nearest_neighbor_iter([lng, lat])
        .take((k * 4).max(32).min(fc.features.len()))
        .map(|entry| {
            let c = *entry.geom();
            let d = haversine_distance(&[lng, lat], &c);
            (entry.data, c, d)
        })
        .collect();

    candidates.sort_by(|a, b| a.2.total_cmp(&b.2));
    candidates.truncate(k);

    let matches = candidates
        .into_iter()
        .map(|(idx, centroid, dist)| SpatialSearchMatch {
            feature_index: idx,
            distance_meters: (dist * 10.0).round() / 10.0,
            centroid,
            properties: fc.features[idx].properties.clone().unwrap_or_default(),
        })
        .collect();

    Ok(SpatialSearchResult { matches })
}

/// Find all features whose centroid lies within `radius_meters` of `(lng, lat)`.
pub fn query_within_radius(
    fc: &FeatureCollection,
    lng: f64,
    lat: f64,
    radius_meters: f64,
) -> Result<SpatialSearchResult, String> {
    validate_finite(lng, "lng")?;
    validate_finite(lat, "lat")?;
    let radius_meters = validate_positive_finite(radius_meters, "radius_meters")?;

    let items = index_features(fc);
    if items.is_empty() {
        return Ok(SpatialSearchResult { matches: vec![] });
    }
    let tree = RTree::bulk_load(items);

    // Conservative degree envelope for initial R-tree window pruning.
    let d_lat = (radius_meters / 110_540.0) * 1.15;
    let d_lng = (radius_meters / (111_320.0 * lat.to_radians().cos().abs().max(0.01))) * 1.15;
    let env = AABB::from_corners([lng - d_lng, lat - d_lat], [lng + d_lng, lat + d_lat]);

    let mut hits: Vec<(usize, [f64; 2], f64)> = tree
        .locate_in_envelope_intersecting(env)
        .filter_map(|entry| {
            let c = *entry.geom();
            let d = haversine_distance(&[lng, lat], &c);
            (d <= radius_meters).then_some((entry.data, c, d))
        })
        .collect();

    hits.sort_by(|a, b| a.2.total_cmp(&b.2));
    hits.truncate(1_000);

    let matches = hits
        .into_iter()
        .map(|(idx, centroid, dist)| SpatialSearchMatch {
            feature_index: idx,
            distance_meters: (dist * 10.0).round() / 10.0,
            centroid,
            properties: fc.features[idx].properties.clone().unwrap_or_default(),
        })
        .collect();

    Ok(SpatialSearchResult { matches })
}

fn index_features(fc: &FeatureCollection) -> Vec<GeomWithData<[f64; 2], usize>> {
    fc.features
        .iter()
        .enumerate()
        .filter_map(|(i, f)| {
            let c = f.geometry.as_ref().and_then(compute_geom_centroid)?;
            Some(GeomWithData::new([c[0], c[1]], i))
        })
        .collect()
}
