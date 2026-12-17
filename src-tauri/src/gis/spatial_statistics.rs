//! Spatial Statistics toolbox: measuring geographic distributions and
//! pattern analysis (exact Cliff & Ord Moran's I randomization variance,
//! aligned Getis-Ord Gi*, fault-tolerant OLS, properly anchored directional mean).

use crate::gis::centroid::compute_geom_centroid;
use crate::gis::metrics::haversine_distance;
use crate::gis::validate::coord_xy;
use geojson::{Feature, FeatureCollection, Value as GeoValue};
use serde_json::{json, Map, Value as JsonValue};
use std::collections::HashMap;

fn centroid_of(feature: &Feature) -> Option<(f64, f64)> {
    let geom = feature.geometry.as_ref()?;
    let c = compute_geom_centroid(geom)?;
    Some((c[0], c[1]))
}

fn numeric_field(feature: &Feature, field: &str) -> Option<f64> {
    feature
        .properties
        .as_ref()?
        .get(field)?
        .as_f64()
        .filter(|v| v.is_finite())
}

fn require_field(fc: &FeatureCollection, field: Option<&str>) -> Result<String, String> {
    field
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .ok_or_else(|| "a numeric attribute field is required".to_string())
        .and_then(|f| {
            if fc.features.iter().any(|ft| numeric_field(ft, &f).is_some()) {
                Ok(f)
            } else {
                Err(format!("field '{f}' not found or non-numeric"))
            }
        })
}

fn point_feature(lng: f64, lat: f64, props: Map<String, JsonValue>) -> Feature {
    Feature {
        bbox: None,
        geometry: Some(geojson::Geometry::new(GeoValue::Point(vec![lng, lat]))),
        id: None,
        properties: Some(props),
        foreign_members: None,
    }
}

/// Mean center: average x/y of all feature centroids.
pub fn mean_center(fc: &FeatureCollection) -> Result<(FeatureCollection, JsonValue), String> {
    let centroids: Vec<_> = fc.features.iter().filter_map(centroid_of).collect();
    if centroids.is_empty() {
        return Err("no geometry to measure".into());
    }
    let n = centroids.len() as f64;
    let lng = centroids.iter().map(|c| c.0).sum::<f64>() / n;
    let lat = centroids.iter().map(|c| c.1).sum::<f64>() / n;

    let out = FeatureCollection {
        bbox: None,
        features: vec![point_feature(
            lng,
            lat,
            Map::from_iter([("type".into(), json!("Mean Center"))]),
        )],
        foreign_members: None,
    };
    Ok((
        out,
        json!({ "feature_count": fc.features.len(), "center_lng": lng, "center_lat": lat }),
    ))
}

/// Median center: geometric median minimizing total haversine distance (Weiszfeld iteration).
pub fn median_center(fc: &FeatureCollection) -> Result<(FeatureCollection, JsonValue), String> {
    let centroids: Vec<_> = fc.features.iter().filter_map(centroid_of).collect();
    if centroids.is_empty() {
        return Err("no geometry to measure".into());
    }
    let (mut cx, mut cy) = (
        centroids.iter().map(|c| c.0).sum::<f64>() / centroids.len() as f64,
        centroids.iter().map(|c| c.1).sum::<f64>() / centroids.len() as f64,
    );
    for _ in 0..200 {
        let mut num_x = 0.0;
        let mut num_y = 0.0;
        let mut den = 0.0;
        for &(lng, lat) in &centroids {
            let d = (haversine_distance(&[cx, cy], &[lng, lat]) + 1.0).recip();
            num_x += lng * d;
            num_y += lat * d;
            den += d;
        }
        if den <= 0.0 || !den.is_finite() {
            break;
        }
        let (nx, ny) = (num_x / den, num_y / den);
        if (nx - cx).abs() < 1e-9 && (ny - cy).abs() < 1e-9 {
            cx = nx;
            cy = ny;
            break;
        }
        cx = nx;
        cy = ny;
    }

    let out = FeatureCollection {
        bbox: None,
        features: vec![point_feature(
            cx,
            cy,
            Map::from_iter([("type".into(), json!("Median Center"))]),
        )],
        foreign_members: None,
    };
    Ok((
        out,
        json!({ "feature_count": fc.features.len(), "center_lng": cx, "center_lat": cy }),
    ))
}

/// Linear directional mean: mean orientation of line features as a compass
/// bearing (0° = North, 90° = East), anchored at the mean center of the lines.
pub fn linear_directional_mean(
    fc: &FeatureCollection,
) -> Result<(FeatureCollection, JsonValue), String> {
    let mut east_sum = 0.0;
    let mut north_sum = 0.0;
    let mut center_lng_sum = 0.0;
    let mut center_lat_sum = 0.0;
    let mut total_span = 0.0;
    let mut lines = 0usize;

    for feature in &fc.features {
        let Some(geom) = &feature.geometry else {
            continue;
        };
        let segments: Vec<&Vec<Vec<f64>>> = match &geom.value {
            GeoValue::LineString(ls) => vec![ls],
            GeoValue::MultiLineString(lss) => lss.iter().collect(),
            _ => continue,
        };
        for ls in segments {
            let valid: Vec<(f64, f64)> = ls.iter().filter_map(|c| coord_xy(c)).collect();
            if valid.len() < 2 {
                continue;
            }
            let (x1, y1) = valid[0];
            let (x2, y2) = valid[valid.len() - 1];
            let mid_lat = (y1 + y2) / 2.0;
            let cos_lat = mid_lat.to_radians().cos().abs().max(0.01);
            let dx_m = (x2 - x1) * 111_320.0 * cos_lat;
            let dy_m = (y2 - y1) * 110_540.0;
            east_sum += dx_m;
            north_sum += dy_m;
            total_span += (dx_m * dx_m + dy_m * dy_m).sqrt();
            center_lng_sum += (x1 + x2) / 2.0;
            center_lat_sum += mid_lat;
            lines += 1;
        }
    }
    if lines == 0 {
        return Err("no line geometry to measure".into());
    }

    // Compass bearing clockwise from North: atan2(east, north)
    let theta = east_sum.atan2(north_sum);
    let bearing = (theta.to_degrees() + 360.0) % 360.0;
    let cx = center_lng_sum / lines as f64;
    let cy = center_lat_sum / lines as f64;
    let mean_len_m = (total_span / lines as f64).max(1_000.0);
    let cos_c = cy.to_radians().cos().abs().max(0.01);
    let half_dx_deg = (mean_len_m * 0.5 * theta.sin()) / (111_320.0 * cos_c);
    let half_dy_deg = (mean_len_m * 0.5 * theta.cos()) / 110_540.0;

    let out = FeatureCollection {
        bbox: None,
        features: vec![Feature {
            bbox: None,
            geometry: Some(geojson::Geometry::new(GeoValue::LineString(vec![
                vec![cx - half_dx_deg, (cy - half_dy_deg).clamp(-89.9, 89.9)],
                vec![cx + half_dx_deg, (cy + half_dy_deg).clamp(-89.9, 89.9)],
            ]))),
            id: None,
            properties: Some(Map::from_iter([
                ("type".into(), json!("Linear Directional Mean")),
                (
                    "bearing_deg".into(),
                    json!((bearing * 100.0).round() / 100.0),
                ),
                (
                    "mean_length_km".into(),
                    json!((mean_len_m / 1000.0 * 100.0).round() / 100.0),
                ),
            ])),
            foreign_members: None,
        }],
        foreign_members: None,
    };
    Ok((
        out,
        json!({
            "line_count": lines,
            "direction_deg": (bearing * 10.0).round() / 10.0,
            "direction_rad": (theta * 1000.0).round() / 1000.0,
            "center_lng": (cx * 10_000.0).round() / 10_000.0,
            "center_lat": (cy * 10_000.0).round() / 10_000.0,
            "mean_length_km": (mean_len_m / 1000.0 * 100.0).round() / 100.0
        }),
    ))
}

/// Global Moran's I: spatial autocorrelation with exact Cliff & Ord (1981)
/// scale-invariant randomization variance (`S0`, `S1`, `S2`, kurtosis `b2`).
pub fn morans_i(
    fc: &FeatureCollection,
    field: &str,
) -> Result<(FeatureCollection, JsonValue), String> {
    let field = require_field(fc, Some(field))?;
    let samples: Vec<(f64, f64, f64)> = fc
        .features
        .iter()
        .filter_map(|f| Some((centroid_of(f)?, numeric_field(f, &field)?)))
        .map(|((x, y), v)| (x, y, v))
        .collect();
    let count = samples.len();
    if count < 3 {
        return Err("Moran's I requires at least 3 features with the field".into());
    }

    let n = count as f64;
    let mean = samples.iter().map(|s| s.2).sum::<f64>() / n;
    let z_dev: Vec<f64> = samples.iter().map(|s| s.2 - mean).collect();
    let m2_sum: f64 = z_dev.iter().map(|d| d * d).sum();
    if m2_sum == 0.0 {
        return Err("field has zero variance; Moran's I is undefined".into());
    }
    let m4_sum: f64 = z_dev.iter().map(|d| d.powi(4)).sum();
    let b2 = (n * m4_sum) / (m2_sum * m2_sum);

    // Symmetric inverse-distance weights matrix: accumulate S0, S1, row sums for S2.
    let mut num = 0.0;
    let mut s0 = 0.0;
    let mut s1 = 0.0;
    let mut row_sums = vec![0.0; count];

    for i in 0..count {
        for j in (i + 1)..count {
            let d =
                haversine_distance(&[samples[i].0, samples[i].1], &[samples[j].0, samples[j].1])
                    .max(1.0);
            let w = 1.0 / d;
            // Ordered pairs (i,j) and (j,i) both contribute w.
            num += 2.0 * w * z_dev[i] * z_dev[j];
            s0 += 2.0 * w;
            // S1 = 0.5 * sum_{i!=j} (w_ij + w_ji)^2 = 4 * sum_{i<j} w_ij^2
            s1 += 4.0 * w * w;
            row_sums[i] += w;
            row_sums[j] += w;
        }
    }
    // S2 = sum_i (w_{i.} + w_{.i})^2 = 4 * sum_i (row_sums[i])^2
    let s2: f64 = row_sums.iter().map(|&rs| 4.0 * rs * rs).sum();

    let i_stat = (n / s0) * (num / m2_sum);
    let expected = -1.0 / (n - 1.0);

    let s0_sq = s0 * s0;
    let e_i2 = if count >= 4 {
        let a = n * ((n * n - 3.0 * n + 3.0) * s1 - n * s2 + 3.0 * s0_sq);
        let d_term = b2 * ((n * n - n) * s1 - 2.0 * n * s2 + 6.0 * s0_sq);
        let denom = (n - 1.0) * (n - 2.0) * (n - 3.0) * s0_sq;
        (a - d_term) / denom
    } else {
        // Normality assumption fallback for n == 3 (avoids division by n - 3 = 0).
        (n * n * s1 - n * s2 + 3.0 * s0_sq) / ((n * n - 1.0) * s0_sq)
    };

    let var = (e_i2 - expected * expected).max(0.0);
    let z = if var > 1e-18 {
        (i_stat - expected) / var.sqrt()
    } else {
        0.0
    };
    let p = 2.0 * (1.0 - normal_cdf(z.abs()));

    Ok((
        fc.clone(),
        json!({
            "morans_i": (i_stat * 10_000.0).round() / 10_000.0,
            "expected_i": (expected * 10_000.0).round() / 10_000.0,
            "variance": (var * 1_000_000.0).round() / 1_000_000.0,
            "z_score": (z * 1000.0).round() / 1000.0,
            "p_value": (p * 10_000.0).round() / 10_000.0,
            "pattern": if z > 1.96 { "clustered" } else if z < -1.96 { "dispersed" } else { "random" },
            "field": field,
            "feature_count": count
        }),
    ))
}

/// Getis-Ord Gi* hot spot analysis with exact original-feature index mapping
/// (never misaligns z-scores when some features have null values).
pub fn getis_ord_gi(
    fc: &FeatureCollection,
    field: &str,
    band_meters: Option<f64>,
) -> Result<(FeatureCollection, JsonValue), String> {
    let field = require_field(fc, Some(field))?;
    if let Some(bm) = band_meters {
        if !bm.is_finite() || bm <= 0.0 {
            return Err("band_meters must be finite and positive".into());
        }
    }

    let mut samples: Vec<(f64, f64, f64)> = Vec::new();
    let mut feat_to_sample: HashMap<usize, usize> = HashMap::new();

    for (feat_idx, f) in fc.features.iter().enumerate() {
        if let (Some((x, y)), Some(v)) = (centroid_of(f), numeric_field(f, &field)) {
            let s_idx = samples.len();
            samples.push((x, y, v));
            feat_to_sample.insert(feat_idx, s_idx);
        }
    }
    if samples.len() < 3 {
        return Err("Getis-Ord Gi* requires at least 3 features with the field".into());
    }

    let n = samples.len() as f64;
    let sum_all: f64 = samples.iter().map(|s| s.2).sum();
    let sq_all: f64 = samples.iter().map(|s| s.2 * s.2).sum();
    let mean = sum_all / n;
    let s = (sq_all / n - mean * mean).max(0.0).sqrt().max(1e-12);

    let band = band_meters_or_adaptive(&samples, band_meters);

    let mut out_features = Vec::with_capacity(fc.features.len());
    let mut hot = 0usize;
    let mut cold = 0usize;

    for (feat_idx, feature) in fc.features.iter().enumerate() {
        let Some(&s_idx) = feat_to_sample.get(&feat_idx) else {
            out_features.push(feature.clone());
            continue;
        };
        let (sx, sy, xi) = samples[s_idx];

        let mut sum_w = 0.0;
        let mut sum_wx = 0.0;
        let mut sum_w2 = 0.0;
        for (j, &(xj, yj, vj)) in samples.iter().enumerate() {
            let w = if j == s_idx || haversine_distance(&[sx, sy], &[xj, yj]) <= band {
                1.0
            } else {
                0.0
            };
            sum_w += w;
            sum_wx += w * vj;
            sum_w2 += w * w;
        }
        let num = sum_wx - mean * sum_w;
        let den = s * (((n * sum_w2 - sum_w * sum_w) / (n - 1.0)).max(1e-12)).sqrt();
        let z = num / den;
        let class = if z >= 2.576 {
            hot += 1;
            "hot_99pct"
        } else if z >= 1.96 {
            hot += 1;
            "hot_95pct"
        } else if z <= -2.576 {
            cold += 1;
            "cold_99pct"
        } else if z <= -1.96 {
            cold += 1;
            "cold_95pct"
        } else {
            "not_significant"
        };

        let mut props = feature.properties.clone().unwrap_or_default();
        props.insert("gi_z_score".into(), json!((z * 1000.0).round() / 1000.0));
        props.insert(
            "gi_p_value".into(),
            json!((p_value(z) * 10_000.0).round() / 10_000.0),
        );
        props.insert("gi_class".into(), json!(class));
        props.insert(format!("gi_source_{field}"), json!(xi));
        out_features.push(Feature {
            bbox: feature.bbox.clone(),
            geometry: feature.geometry.clone(),
            id: feature.id.clone(),
            properties: Some(props),
            foreign_members: feature.foreign_members.clone(),
        });
    }

    Ok((
        FeatureCollection {
            bbox: fc.bbox.clone(),
            features: out_features,
            foreign_members: None,
        },
        json!({
            "field": field,
            "band_meters": (band * 10.0).round() / 10.0,
            "feature_count": samples.len(),
            "hot_spots": hot,
            "cold_spots": cold,
            "confidence": "95%/99% (z ≥ ±1.96/±2.576)"
        }),
    ))
}

/// Ordinary Least Squares regression (skips individual incomplete rows cleanly
/// instead of wiping all previously collected rows).
pub fn ols_regression(
    fc: &FeatureCollection,
    dependent: &str,
    explanatory: &[String],
) -> Result<(FeatureCollection, JsonValue), String> {
    let dep = require_field(fc, Some(dependent))?;
    if explanatory.is_empty() {
        return Err("at least one explanatory field is required".into());
    }
    if explanatory.len() > 6 {
        return Err("at most 6 explanatory fields are supported".into());
    }
    let mut expl = Vec::with_capacity(explanatory.len());
    for name in explanatory {
        expl.push(require_field(fc, Some(name))?);
    }

    // Collect complete observations [x1..xk, y]; skip only incomplete features!
    let mut rows: Vec<Vec<f64>> = Vec::new();
    for feature in &fc.features {
        let Some(y) = numeric_field(feature, &dep) else {
            continue;
        };
        let mut xs = Vec::with_capacity(expl.len() + 1);
        let mut complete = true;
        for name in &expl {
            match numeric_field(feature, name) {
                Some(v) => xs.push(v),
                None => {
                    complete = false;
                    break;
                }
            }
        }
        if complete {
            xs.push(y);
            rows.push(xs);
        }
    }

    let k = expl.len() + 1;
    if rows.len() < k + 1 {
        return Err(format!(
            "need at least {} complete rows for {} regressor(s); found {}",
            k + 1,
            expl.len(),
            rows.len()
        ));
    }

    let mut ata = vec![vec![0.0; k]; k];
    let mut atb = vec![0.0; k];
    for row in &rows {
        let mut x = Vec::with_capacity(k);
        x.push(1.0);
        x.extend_from_slice(&row[..k - 1]);
        let y = row[k - 1];
        for i in 0..k {
            for j in 0..k {
                ata[i][j] += x[i] * x[j];
            }
            atb[i] += x[i] * y;
        }
    }
    let beta =
        solve_linear(&ata, &atb).ok_or("regressors are singular (check for duplicated fields)")?;

    let n = rows.len() as f64;
    let mean_y = rows.iter().map(|r| r[k - 1]).sum::<f64>() / n;
    let (mut sst, mut sse) = (0.0, 0.0);
    for row in &rows {
        let mut x = Vec::with_capacity(k);
        x.push(1.0);
        x.extend_from_slice(&row[..k - 1]);
        let y = row[k - 1];
        let pred: f64 = beta.iter().zip(&x).map(|(b, v)| b * v).sum();
        sse += (y - pred).powi(2);
        sst += (y - mean_y).powi(2);
    }
    let r2 = if sst > 0.0 { 1.0 - sse / sst } else { 0.0 };
    let adj_r2 = 1.0 - (1.0 - r2) * (n - 1.0) / (n - k as f64);
    let aic = if sse > 1e-18 {
        n * (sse / n).ln() + 2.0 * k as f64
    } else {
        0.0
    };

    let mut out_features = Vec::with_capacity(fc.features.len());
    for feature in &fc.features {
        let mut props = feature.properties.clone().unwrap_or_default();
        if let Some(y) = numeric_field(feature, &dep) {
            let mut pred = beta[0];
            let mut complete = true;
            for (i, name) in expl.iter().enumerate() {
                match numeric_field(feature, name) {
                    Some(v) => pred += beta[i + 1] * v,
                    None => {
                        complete = false;
                        break;
                    }
                }
            }
            if complete {
                props.insert("ols_fitted".into(), json!((pred * 1000.0).round() / 1000.0));
                props.insert(
                    "ols_residual".into(),
                    json!(((y - pred) * 1000.0).round() / 1000.0),
                );
            }
        }
        out_features.push(Feature {
            bbox: feature.bbox.clone(),
            geometry: feature.geometry.clone(),
            id: feature.id.clone(),
            properties: Some(props),
            foreign_members: feature.foreign_members.clone(),
        });
    }

    let mut coeffs = Map::new();
    coeffs.insert(
        "intercept".into(),
        json!((beta[0] * 1000.0).round() / 1000.0),
    );
    for (i, name) in expl.iter().enumerate() {
        coeffs.insert(name.clone(), json!((beta[i + 1] * 1000.0).round() / 1000.0));
    }

    Ok((
        FeatureCollection {
            bbox: fc.bbox.clone(),
            features: out_features,
            foreign_members: None,
        },
        json!({
            "dependent": dep,
            "explanatory": expl,
            "coefficients": coeffs,
            "r_squared": (r2 * 10_000.0).round() / 10_000.0,
            "adjusted_r_squared": (adj_r2 * 10_000.0).round() / 10_000.0,
            "aic": (aic * 10.0).round() / 10.0,
            "observations": rows.len()
        }),
    ))
}

fn mean_nn_distance(samples: &[(f64, f64, f64)]) -> f64 {
    let mut total = 0.0;
    for (i, &(x, y, _)) in samples.iter().enumerate() {
        let nn = samples
            .iter()
            .enumerate()
            .filter(|(j, _)| *j != i)
            .map(|(_, &(x2, y2, _))| haversine_distance(&[x, y], &[x2, y2]))
            .fold(f64::INFINITY, f64::min);
        if nn.is_finite() {
            total += nn;
        }
    }
    (total / samples.len().max(1) as f64).max(1.0)
}

fn band_meters_or_adaptive(samples: &[(f64, f64, f64)], band_meters: Option<f64>) -> f64 {
    band_meters.unwrap_or_else(|| mean_nn_distance(samples) * 3.0)
}

fn normal_cdf(x: f64) -> f64 {
    0.5 * (1.0 + erf(x / std::f64::consts::SQRT_2))
}

fn erf(x: f64) -> f64 {
    let sign = if x < 0.0 { -1.0 } else { 1.0 };
    let x = x.abs();
    let a1 = 0.254829592;
    let a2 = -0.284496736;
    let a3 = 1.421413741;
    let a4 = -1.453152027;
    let a5 = 1.061405429;
    let p = 0.3275911;
    let t = 1.0 / (1.0 + p * x);
    let y = 1.0 - (((((a5 * t + a4) * t) + a3) * t + a2) * t + a1) * t * (-x * x).exp();
    sign * y
}

fn p_value(z: f64) -> f64 {
    2.0 * (1.0 - normal_cdf(z.abs()))
}

/// Gaussian elimination with partial pivoting and dimension validation; `None` if singular.
pub(crate) fn solve_linear(a: &[Vec<f64>], b: &[f64]) -> Option<Vec<f64>> {
    let n = b.len();
    if n == 0 || a.len() != n || a.iter().any(|row| row.len() != n) {
        return None;
    }
    let mut m: Vec<Vec<f64>> = a.to_vec();
    for i in 0..n {
        m[i].push(b[i]);
    }
    for col in 0..n {
        let pivot = (col..n).max_by(|&i, &j| m[i][col].abs().total_cmp(&m[j][col].abs()))?;
        if !m[pivot][col].is_finite() || m[pivot][col].abs() < 1e-12 {
            return None;
        }
        m.swap(pivot, col);
        let pivot_row = m[col][col..=n].to_vec();
        let pivot_pivot = m[col][col];
        for row in m.iter_mut().take(n).skip(col + 1) {
            let factor = row[col] / pivot_pivot;
            for (c, val) in row.iter_mut().enumerate().skip(col) {
                *val -= factor * pivot_row[c - col];
            }
        }
    }
    let mut x = vec![0.0; n];
    for i in (0..n).rev() {
        let mut s = m[i][n];
        for j in (i + 1)..n {
            s -= m[i][j] * x[j];
        }
        let val = s / m[i][i];
        if !val.is_finite() {
            return None;
        }
        x[i] = val;
    }
    Some(x)
}

pub(crate) fn feature_centroids(fc: &FeatureCollection) -> Vec<(f64, f64)> {
    fc.features.iter().filter_map(centroid_of).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use geojson::Feature;

    fn point_fc(points: &[(f64, f64, f64)]) -> FeatureCollection {
        FeatureCollection {
            bbox: None,
            features: points
                .iter()
                .map(|&(x, y, v)| {
                    let mut props = Map::new();
                    props.insert("value".into(), json!(v));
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
    fn test_mean_and_median_center() {
        let fc = point_fc(&[(0.0, 0.0, 1.0), (10.0, 10.0, 2.0), (20.0, 0.0, 3.0)]);
        let (out, summary) = mean_center(&fc).unwrap();
        assert_eq!(out.features.len(), 1);
        assert_eq!(summary["center_lng"], 10.0);
        let (_, med) = median_center(&fc).unwrap();
        assert!(med["center_lng"].as_f64().unwrap().abs() < 15.0);
    }

    #[test]
    fn test_morans_i_positive_and_valid_z_score() {
        let fc = point_fc(&[
            (0.0, 0.0, 10.0),
            (0.01, 0.0, 10.5),
            (0.02, 0.0, 11.0),
            (5.0, 5.0, 50.0),
            (5.01, 5.0, 50.5),
            (5.02, 5.0, 51.0),
        ]);
        let (_, summary) = morans_i(&fc, "value").unwrap();
        assert!(summary["morans_i"].as_f64().unwrap() > 0.5);
        // With the fixed Cliff & Ord variance, z-score must be strictly positive (not 0.0!).
        assert!(summary["z_score"].as_f64().unwrap() > 1.5);
        assert!(summary["variance"].as_f64().unwrap() > 0.0);
    }

    #[test]
    fn test_morans_i_zero_variance_is_error() {
        let fc = point_fc(&[(0.0, 0.0, 5.0), (1.0, 1.0, 5.0), (2.0, 2.0, 5.0)]);
        assert!(morans_i(&fc, "value").is_err());
    }

    #[test]
    fn test_getis_ord_alignment_with_null_feature() {
        let mut fc = point_fc(&[
            (0.0, 0.0, 900.0),
            (0.01, 0.0, 950.0),
            (0.02, 0.0, 980.0),
            (5.0, 5.0, 1.0),
            (5.01, 5.0, 2.0),
            (5.02, 5.0, 3.0),
        ]);
        // Insert a feature with missing value at index 0 to test alignment.
        fc.features.insert(
            0,
            Feature {
                bbox: None,
                geometry: Some(geojson::Geometry::new(GeoValue::Point(vec![2.0, 2.0]))),
                id: None,
                properties: Some(Map::new()),
                foreign_members: None,
            },
        );
        let (out, summary) = getis_ord_gi(&fc, "value", None).unwrap();
        assert_eq!(out.features.len(), 7);
        assert!(summary["hot_spots"].as_u64().unwrap() >= 2);
        assert!(!out.features[0]
            .properties
            .as_ref()
            .unwrap()
            .contains_key("gi_z_score"));
        assert_eq!(
            out.features[1].properties.as_ref().unwrap()["gi_source_value"],
            900.0
        );
        assert!(
            out.features[1].properties.as_ref().unwrap()["gi_z_score"]
                .as_f64()
                .unwrap()
                > 1.5
        );
    }

    #[test]
    fn test_ols_survives_single_missing_row() {
        let mut features: Vec<Feature> = (0..5)
            .map(|i| {
                let mut props = Map::new();
                props.insert("y".into(), json!(2.0 * i as f64 + 1.0));
                props.insert("x".into(), json!(i as f64));
                Feature {
                    bbox: None,
                    geometry: Some(geojson::Geometry::new(GeoValue::Point(vec![0.0, i as f64]))),
                    id: None,
                    properties: Some(props),
                    foreign_members: None,
                }
            })
            .collect();
        // Append a row with missing `x` — must NOT wipe out the 5 valid rows!
        let mut bad = Map::new();
        bad.insert("y".into(), json!(99.0));
        features.push(Feature {
            bbox: None,
            geometry: Some(geojson::Geometry::new(GeoValue::Point(vec![0.0, 9.0]))),
            id: None,
            properties: Some(bad),
            foreign_members: None,
        });
        let fc = FeatureCollection {
            bbox: None,
            features,
            foreign_members: None,
        };
        let (out, summary) = ols_regression(&fc, "y", &["x".to_string()]).unwrap();
        assert_eq!(out.features.len(), 6);
        assert_eq!(summary["observations"], 5);
        assert_eq!(summary["coefficients"]["intercept"], 1.0);
        assert_eq!(summary["coefficients"]["x"], 2.0);
        assert!(summary["r_squared"].as_f64().unwrap() > 0.999);
    }

    #[test]
    fn test_directional_mean_anchored_and_east() {
        let fc = FeatureCollection {
            bbox: None,
            features: vec![Feature {
                bbox: None,
                geometry: Some(geojson::Geometry::new(GeoValue::LineString(vec![
                    vec![10.0, 20.0],
                    vec![11.0, 20.0],
                ]))),
                id: None,
                properties: None,
                foreign_members: None,
            }],
            foreign_members: None,
        };
        let (out, summary) = linear_directional_mean(&fc).unwrap();
        assert_eq!(summary["direction_deg"], 90.0); // due east
                                                    // Must be anchored near (10.5, 20.0) and point East (x1 > x0, y1 ≈ y0)!
        if let GeoValue::LineString(pts) = &out.features[0].geometry.as_ref().unwrap().value {
            assert!((pts[0][1] - 20.0).abs() < 0.01);
            assert!((pts[1][1] - 20.0).abs() < 0.01);
            assert!(pts[1][0] > pts[0][0]);
            assert!(((pts[0][0] + pts[1][0]) / 2.0 - 10.5).abs() < 0.05);
        } else {
            panic!("expected LineString");
        }
    }
}
