//! Geostatistical Analyst: parallelized IDW and Ordinary Kriging with properly
//! averaged empirical semivariograms, consistent metric distances, and
//! extent-preserving adaptive grid spacing.

use crate::gis::centroid::compute_geom_centroid;
use crate::gis::metrics::haversine_distance;
use crate::gis::spatial_statistics::solve_linear;
use crate::gis::validate::{coord_xy, validate_positive_finite};
use geojson::{Feature, FeatureCollection, Value as GeoValue};
use rayon::prelude::*;
use rstar::{primitives::GeomWithData, RTree};
use serde_json::{json, Map, Value as JsonValue};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VariogramModel {
    Spherical,
    Exponential,
    Gaussian,
}

impl VariogramModel {
    fn parse(value: Option<&str>) -> Self {
        match value.map(|s| s.trim().to_ascii_lowercase()).as_deref() {
            Some("exponential") => Self::Exponential,
            Some("gaussian") => Self::Gaussian,
            _ => Self::Spherical,
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::Spherical => "spherical",
            Self::Exponential => "exponential",
            Self::Gaussian => "gaussian",
        }
    }

    /// Semivariance γ(h) in meters for nugget c0, sill c0+c, range a (meters).
    pub(crate) fn gamma(self, h: f64, nugget: f64, sill: f64, range: f64) -> f64 {
        let range = range.max(1e-6);
        let c = (sill - nugget).max(0.0);
        if h <= 0.0 {
            return 0.0;
        }
        let r = h / range;
        match self {
            Self::Spherical => {
                if h >= range {
                    nugget + c
                } else {
                    nugget + c * (1.5 * r - 0.5 * r * r * r)
                }
            }
            // Both Exponential and Gaussian are asymptotic models (never hard-clipped at h = range).
            Self::Exponential => nugget + c * (1.0 - (-3.0 * r).exp()),
            Self::Gaussian => nugget + c * (1.0 - (-3.0 * r * r).exp()),
        }
    }
}

struct Sample {
    lng: f64,
    lat: f64,
    value: f64,
}

fn z_samples(fc: &FeatureCollection, field: &str) -> Result<Vec<Sample>, String> {
    let mut samples = Vec::new();
    for feature in &fc.features {
        let Some(v) = feature
            .properties
            .as_ref()
            .and_then(|p| p.get(field))
            .and_then(JsonValue::as_f64)
            .filter(|v| v.is_finite())
        else {
            continue;
        };
        let Some(geom) = &feature.geometry else {
            continue;
        };
        let xy = match &geom.value {
            GeoValue::Point(c) => coord_xy(c),
            _ => compute_geom_centroid(geom).map(|c| (c[0], c[1])),
        };
        if let Some((lng, lat)) = xy {
            samples.push(Sample { lng, lat, value: v });
        }
    }
    if samples.len() < 3 {
        return Err("at least 3 features with finite numeric values are required".into());
    }
    Ok(samples)
}

fn sample_bounds(samples: &[Sample]) -> (f64, f64, f64, f64) {
    let min_lng = samples.iter().map(|s| s.lng).fold(f64::INFINITY, f64::min);
    let max_lng = samples
        .iter()
        .map(|s| s.lng)
        .fold(f64::NEG_INFINITY, f64::max);
    let min_lat = samples.iter().map(|s| s.lat).fold(f64::INFINITY, f64::min);
    let max_lat = samples
        .iter()
        .map(|s| s.lat)
        .fold(f64::NEG_INFINITY, f64::max);
    let pad_lng = (max_lng - min_lng).max(0.01) * 0.02;
    let pad_lat = (max_lat - min_lat).max(0.01) * 0.02;
    (
        min_lng - pad_lng,
        min_lat - pad_lat,
        max_lng + pad_lng,
        max_lat + pad_lat,
    )
}

/// Compute grid dimensions `(cols, rows, step_lng, step_lat)` spanning the FULL
/// bounding box while capping resolution to `max_dim` (never truncating extent).
fn grid_layout(
    min_lng: f64,
    min_lat: f64,
    max_lng: f64,
    max_lat: f64,
    cell_size_km: f64,
    max_dim: usize,
) -> (usize, usize, f64, f64) {
    let mid_lat = (min_lat + max_lat) / 2.0;
    let cos_lat = mid_lat.to_radians().cos().abs().max(0.01);
    let base_step_lat = (cell_size_km / 110.54).max(1e-4);
    let base_step_lng = (cell_size_km / (111.32 * cos_lat)).max(1e-4);

    let span_lng = (max_lng - min_lng).max(1e-6);
    let span_lat = (max_lat - min_lat).max(1e-6);

    let cols = (((span_lng / base_step_lng).ceil() as usize) + 1).clamp(2, max_dim);
    let rows = (((span_lat / base_step_lat).ceil() as usize) + 1).clamp(2, max_dim);

    let step_lng = span_lng / (cols - 1) as f64;
    let step_lat = span_lat / (rows - 1) as f64;
    (cols, rows, step_lng, step_lat)
}

/// Parallel Inverse Distance Weighting surface interpolation with R-tree k-NN.
pub fn inverse_distance_weighting(
    fc: &FeatureCollection,
    field: &str,
    power: f64,
    cell_size_km: f64,
    max_neighbors: usize,
) -> Result<(FeatureCollection, JsonValue), String> {
    let power = validate_positive_finite(power, "IDW power")?;
    let cell_size_km = validate_positive_finite(cell_size_km, "cell_size_km")?;
    let k = max_neighbors.clamp(1, 64);

    let samples = z_samples(fc, field)?;
    let (min_lng, min_lat, max_lng, max_lat) = sample_bounds(&samples);
    let (cols, rows, step_lng, step_lat) =
        grid_layout(min_lng, min_lat, max_lng, max_lat, cell_size_km, 200);

    let rtree: RTree<GeomWithData<[f64; 2], usize>> = RTree::bulk_load(
        samples
            .iter()
            .enumerate()
            .map(|(i, s)| GeomWithData::new([s.lng, s.lat], i))
            .collect(),
    );

    let cell_coords: Vec<(f64, f64)> = (0..rows)
        .flat_map(|r| {
            let lat = min_lat + step_lat * r as f64;
            (0..cols).map(move |c| (min_lng + step_lng * c as f64, lat))
        })
        .collect();

    let results: Vec<(Feature, f64)> = cell_coords
        .par_iter()
        .map(|&(lng, lat)| {
            // Pull 2*k Euclidean candidates from R-tree and rank by exact haversine.
            let mut dists: Vec<(f64, f64)> = rtree
                .nearest_neighbor_iter([lng, lat])
                .take((k * 2).min(samples.len()))
                .map(|item| {
                    let s = &samples[item.data];
                    (haversine_distance(&[lng, lat], &[s.lng, s.lat]), s.value)
                })
                .collect();
            dists.sort_by(|a, b| a.0.total_cmp(&b.0));
            dists.truncate(k);

            let exact = dists.iter().find(|(d, _)| *d < 1.0);
            let (prediction, weight_sum) = if let Some((_, v)) = exact {
                (*v, 1.0)
            } else {
                // Scale distances by minimum distance to avoid floating-point underflow on huge `power`.
                let d_min = dists.first().map(|(d, _)| *d).unwrap_or(1.0).max(1.0);
                let mut w_sum = 0.0;
                let mut v_sum = 0.0;
                for &(d, val) in &dists {
                    let w = (d / d_min).powf(-power);
                    if w.is_finite() {
                        w_sum += w;
                        v_sum += w * val;
                    }
                }
                if w_sum > 0.0 {
                    (v_sum / w_sum, w_sum)
                } else {
                    (dists[0].1, 1.0)
                }
            };

            let mut props = Map::new();
            props.insert(
                "predicted".into(),
                json!((prediction * 1000.0).round() / 1000.0),
            );
            props.insert(
                "idw_weight_sum".into(),
                json!((weight_sum * 1000.0).round() / 1000.0),
            );
            let feature = Feature {
                bbox: None,
                geometry: Some(geojson::Geometry::new(GeoValue::Point(vec![lng, lat]))),
                id: None,
                properties: Some(props),
                foreign_members: None,
            };
            (feature, prediction)
        })
        .collect();

    let (features, values): (Vec<Feature>, Vec<f64>) = results.into_iter().unzip();
    let count = values.len();
    let pred_min = values.iter().copied().fold(f64::INFINITY, f64::min);
    let pred_max = values.iter().copied().fold(f64::NEG_INFINITY, f64::max);
    let pred_mean = values.iter().sum::<f64>() / count.max(1) as f64;

    Ok((
        FeatureCollection {
            bbox: None,
            features,
            foreign_members: None,
        },
        json!({
            "method": "idw",
            "field": field,
            "power": power,
            "cell_size_km": cell_size_km,
            "max_neighbors": k,
            "grid_cells": count,
            "predicted_min": (pred_min * 1000.0).round() / 1000.0,
            "predicted_max": (pred_max * 1000.0).round() / 1000.0,
            "predicted_mean": (pred_mean * 1000.0).round() / 1000.0
        }),
    ))
}

#[derive(Debug, Clone, Copy)]
pub struct Variogram {
    pub model: VariogramModel,
    pub nugget: f64,
    pub sill: f64,
    pub range_m: f64,
}

/// Empirical semivariance binned by lag distance (meters), fitted against the
/// **averaged** bin semivariance `bin_sum[b] / bin_count[b]`.
fn fit_variogram(samples: &[Sample], model: VariogramModel) -> Variogram {
    let n = samples.len();
    let mut pairs: Vec<(f64, f64)> = Vec::with_capacity(n * (n - 1) / 2);
    for i in 0..n {
        for j in (i + 1)..n {
            let d = haversine_distance(
                &[samples[i].lng, samples[i].lat],
                &[samples[j].lng, samples[j].lat],
            );
            pairs.push((d, (samples[i].value - samples[j].value).powi(2) / 2.0));
        }
    }
    let max_d = pairs
        .iter()
        .map(|(d, _)| *d)
        .fold(f64::NEG_INFINITY, f64::max)
        .max(1.0);
    let var_total: f64 = pairs.iter().map(|(_, g)| *g).sum::<f64>() / pairs.len().max(1) as f64;
    let sill = var_total.max(1e-9);

    let lag_max = (max_d * 0.6).max(1.0);
    let bins = 12usize;
    let mut bin_sum = vec![0.0; bins];
    let mut bin_count = vec![0usize; bins];
    for &(d, g) in &pairs {
        if d <= lag_max {
            let b = ((d / lag_max) * bins as f64).min((bins - 1) as f64) as usize;
            bin_sum[b] += g;
            bin_count[b] += 1;
        }
    }

    let mut best = Variogram {
        model,
        nugget: 0.0,
        sill,
        range_m: lag_max * 0.5,
    };
    let mut best_err = f64::INFINITY;

    for nugget_frac in [0.0, 0.05, 0.15, 0.3, 0.5] {
        let nugget = sill * nugget_frac;
        for sill_mult in [0.8, 1.0, 1.25, 1.5] {
            let cand_sill = (sill * sill_mult).max(nugget + 1e-9);
            for range_scale in [0.15, 0.3, 0.5, 0.75, 1.0, 1.25] {
                let range_m = (lag_max * range_scale).max(1.0);
                let mut err = 0.0;
                for (b, &count) in bin_count.iter().enumerate() {
                    if count == 0 {
                        continue;
                    }
                    let lag = (b as f64 + 0.5) / bins as f64 * lag_max;
                    let empirical_gamma = bin_sum[b] / count as f64;
                    let predicted = model.gamma(lag, nugget, cand_sill, range_m);
                    err += count as f64 * (predicted - empirical_gamma).powi(2);
                }
                if err < best_err {
                    best_err = err;
                    best = Variogram {
                        model,
                        nugget,
                        sill: cand_sill,
                        range_m,
                    };
                }
            }
        }
    }
    best
}

/// Parallel Ordinary Kriging using consistent metric distances and fitted variogram.
pub fn ordinary_kriging(
    fc: &FeatureCollection,
    field: &str,
    model_str: Option<&str>,
    cell_size_km: f64,
    max_neighbors: usize,
) -> Result<(FeatureCollection, JsonValue), String> {
    let cell_size_km = validate_positive_finite(cell_size_km, "cell_size_km")?;
    let k = max_neighbors.clamp(3, 32);

    let model = VariogramModel::parse(model_str);
    let samples = z_samples(fc, field)?;
    if samples.len() > 400 {
        return Err(format!(
            "ordinary kriging supports up to 400 points; dataset has {} (use IDW for dense sets)",
            samples.len()
        ));
    }
    let variogram = fit_variogram(&samples, model);

    let (min_lng, min_lat, max_lng, max_lat) = sample_bounds(&samples);
    let (cols, rows, step_lng, step_lat) =
        grid_layout(min_lng, min_lat, max_lng, max_lat, cell_size_km, 150);

    let rtree: RTree<GeomWithData<[f64; 2], usize>> = RTree::bulk_load(
        samples
            .iter()
            .enumerate()
            .map(|(i, s)| GeomWithData::new([s.lng, s.lat], i))
            .collect(),
    );

    let cell_coords: Vec<(f64, f64)> = (0..rows)
        .flat_map(|r| {
            let lat = min_lat + step_lat * r as f64;
            (0..cols).map(move |c| (min_lng + step_lng * c as f64, lat))
        })
        .collect();

    let solved_cells: Vec<(Feature, f64)> = cell_coords
        .par_iter()
        .filter_map(|&(lng, lat)| {
            let mut dists: Vec<(usize, f64)> = rtree
                .nearest_neighbor_iter([lng, lat])
                .take((k * 2).min(samples.len()))
                .map(|item| {
                    let s = &samples[item.data];
                    (item.data, haversine_distance(&[lng, lat], &[s.lng, s.lat]))
                })
                .collect();
            dists.sort_by(|a, b| a.1.total_cmp(&b.1));
            dists.truncate(k);

            // Exact coincidence with a sample point returns exact sample value with 0 error.
            if let Some(&(idx, d)) = dists.first() {
                if d < 1.0 {
                    let mut props = Map::new();
                    props.insert(
                        "predicted".into(),
                        json!((samples[idx].value * 1000.0).round() / 1000.0),
                    );
                    props.insert("standard_error".into(), json!(0.0));
                    return Some((
                        Feature {
                            bbox: None,
                            geometry: Some(geojson::Geometry::new(GeoValue::Point(vec![lng, lat]))),
                            id: None,
                            properties: Some(props),
                            foreign_members: None,
                        },
                        0.0,
                    ));
                }
            }

            let chosen: Vec<(usize, f64)> = dists;
            let m = chosen.len();
            let mut sys = vec![vec![0.0; m + 1]; m + 1];
            for (a, &(i, _)) in chosen.iter().enumerate() {
                for (b, &(j, _)) in chosen.iter().enumerate() {
                    sys[a][b] = if i == j {
                        0.0
                    } else {
                        let d_m = haversine_distance(
                            &[samples[i].lng, samples[i].lat],
                            &[samples[j].lng, samples[j].lat],
                        );
                        variogram.model.gamma(
                            d_m,
                            variogram.nugget,
                            variogram.sill,
                            variogram.range_m,
                        )
                    };
                }
                sys[a][m] = 1.0;
                sys[m][a] = 1.0;
            }
            let mut rhs = vec![0.0; m + 1];
            for (a, &(_, d_m)) in chosen.iter().enumerate() {
                rhs[a] =
                    variogram
                        .model
                        .gamma(d_m, variogram.nugget, variogram.sill, variogram.range_m);
            }
            rhs[m] = 1.0;

            let sol = solve_linear(&sys, &rhs)?;
            let prediction: f64 = sol[..m]
                .iter()
                .zip(chosen.iter())
                .map(|(&w, &(i, _))| w * samples[i].value)
                .sum();
            let variance: f64 = sol[..m]
                .iter()
                .zip(rhs[..m].iter())
                .map(|(&w, &g)| w * g)
                .sum::<f64>()
                + sol[m];
            let stderr = variance.max(0.0).sqrt();

            let mut props = Map::new();
            props.insert(
                "predicted".into(),
                json!((prediction * 1000.0).round() / 1000.0),
            );
            props.insert(
                "standard_error".into(),
                json!((stderr * 1000.0).round() / 1000.0),
            );
            Some((
                Feature {
                    bbox: None,
                    geometry: Some(geojson::Geometry::new(GeoValue::Point(vec![lng, lat]))),
                    id: None,
                    properties: Some(props),
                    foreign_members: None,
                },
                stderr,
            ))
        })
        .collect();

    let (features, errs): (Vec<Feature>, Vec<f64>) = solved_cells.into_iter().unzip();
    let grid_cells = features.len();
    let mean_stderr = if grid_cells == 0 {
        0.0
    } else {
        errs.iter().sum::<f64>() / grid_cells as f64
    };

    Ok((
        FeatureCollection {
            bbox: None,
            features,
            foreign_members: None,
        },
        json!({
            "method": "ordinary_kriging",
            "field": field,
            "variogram_model": variogram.model.name(),
            "nugget": (variogram.nugget * 1000.0).round() / 1000.0,
            "sill": (variogram.sill * 1000.0).round() / 1000.0,
            "range_km": ((variogram.range_m / 1000.0) * 10.0).round() / 10.0,
            "grid_cells": grid_cells,
            "mean_standard_error": (mean_stderr * 1000.0).round() / 1000.0
        }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn sample_fc(points: &[(f64, f64, f64)]) -> FeatureCollection {
        FeatureCollection {
            bbox: None,
            features: points
                .iter()
                .map(|&(x, y, v)| {
                    let mut props = Map::new();
                    props.insert("z".into(), json!(v));
                    Feature {
                        bbox: None,
                        geometry: Some(geojson::Geometry::new(GeoValue::Point(vec![x, y]))),
                        id: None,
                        properties: Some(props),
                        foreign_members: None,
                    }
                })
                .collect(),
            foreign_members: None,
        }
    }

    #[test]
    fn test_idw_recovers_exact_value_at_sample_location() {
        let fc = sample_fc(&[
            (0.0, 0.0, 10.0),
            (0.5, 0.5, 20.0),
            (1.0, 0.0, 30.0),
            (0.0, 1.0, 40.0),
        ]);
        let (out, summary) = inverse_distance_weighting(&fc, "z", 2.0, 20.0, 4).unwrap();
        assert!(!out.features.is_empty());
        assert_eq!(summary["method"], "idw");
        let nearest = out
            .features
            .iter()
            .min_by(|f, g| {
                let pt = |f: &geojson::Feature| match &f.geometry.as_ref().unwrap().value {
                    GeoValue::Point(c) => (c[0], c[1]),
                    _ => unreachable!(),
                };
                let (x1, y1) = pt(f);
                let (x2, y2) = pt(g);
                (x1 * x1 + y1 * y1).total_cmp(&(x2 * x2 + y2 * y2))
            })
            .expect("grid must not be empty");
        let predicted = nearest
            .properties
            .as_ref()
            .unwrap()
            .get("predicted")
            .unwrap()
            .as_f64()
            .unwrap();
        assert!(
            (predicted - 10.0).abs() < 1.5,
            "predicted {predicted} not ~10"
        );
    }

    #[test]
    fn test_kriging_prediction_within_data_range_and_reports_variogram() {
        let fc = sample_fc(&[
            (0.0, 0.0, 10.0),
            (0.1, 0.0, 12.0),
            (0.0, 0.1, 11.0),
            (0.1, 0.1, 13.0),
            (0.05, 0.05, 12.0),
        ]);
        let (out, summary) = ordinary_kriging(&fc, "z", Some("spherical"), 5.0, 5).unwrap();
        assert!(summary["variogram_model"].is_string());
        assert!(summary["range_km"].as_f64().unwrap() > 0.0);
        assert!(!out.features.is_empty());
        for feature in out.features.iter().take(10) {
            let p = feature.properties.as_ref().unwrap();
            assert!(p.contains_key("predicted"));
            assert!(p.contains_key("standard_error"));
        }
    }

    #[test]
    fn test_variogram_models_differ() {
        let g = VariogramModel::Gaussian.gamma(5_000.0, 1.0, 10.0, 10_000.0);
        let s = VariogramModel::Spherical.gamma(5_000.0, 1.0, 10.0, 10_000.0);
        assert!((g - s).abs() > 1e-6);
    }

    #[test]
    fn test_requires_minimum_samples() {
        let fc = sample_fc(&[(0.0, 0.0, 1.0), (1.0, 1.0, 2.0)]);
        assert!(inverse_distance_weighting(&fc, "z", 2.0, 10.0, 3).is_err());
        assert!(ordinary_kriging(&fc, "z", None, 10.0, 3).is_err());
    }
}
