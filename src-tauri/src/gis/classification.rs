//! Attribute-driven symbology: Equal Interval, Quantile, Fisher-Jenks Natural
//! Breaks, Standard Deviation, and Categorical classification with 9 named
//! perceptually uniform / cartographic color ramps.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;

/// Collect finite numeric values of `field` across all features of a collection.
pub fn numeric_values(fc: &geojson::FeatureCollection, field: &str) -> Vec<f64> {
    fc.features
        .iter()
        .filter_map(|f| f.properties.as_ref()?.get(field))
        .filter_map(|v| match v {
            serde_json::Value::Number(n) => n.as_f64(),
            serde_json::Value::String(s) => s.trim().parse::<f64>().ok(),
            _ => None,
        })
        .filter(|v| v.is_finite())
        .collect()
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct ClassBreak {
    pub min: f64,
    pub max: f64,
    /// Fill color for the class, `#rrggbb`.
    pub color: String,
    pub label: String,
    /// Exact category string for `categorical` symbology.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub category: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ClassificationMethod {
    EqualInterval,
    Quantile,
    Jenks,
    StdDev,
    Categorical,
}

impl ClassificationMethod {
    pub fn parse(raw: &str) -> Result<Self, String> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "equal_interval" | "equalinterval" | "equal" => Ok(Self::EqualInterval),
            "quantile" => Ok(Self::Quantile),
            "jenks" | "natural_breaks" | "naturalbreaks" => Ok(Self::Jenks),
            "std_dev" | "stddev" | "standard_deviation" => Ok(Self::StdDev),
            "categorical" | "unique" | "categories" => Ok(Self::Categorical),
            other => Err(format!(
                "unknown classification method '{other}' (expected equal_interval, quantile, jenks, std_dev, or categorical)"
            )),
        }
    }
}

/// Backward-compatible class breaks with default `ylgnbu` ramp.
pub fn compute_breaks(
    values: &[f64],
    method: ClassificationMethod,
    n_classes: usize,
) -> Result<Vec<ClassBreak>, String> {
    compute_breaks_with_ramp(values, method, n_classes, "ylgnbu")
}

/// Compute numeric class breaks using the chosen method and named color ramp.
pub fn compute_breaks_with_ramp(
    values: &[f64],
    method: ClassificationMethod,
    n_classes: usize,
    ramp: &str,
) -> Result<Vec<ClassBreak>, String> {
    let n_classes = n_classes.clamp(2, 12);
    let mut sorted: Vec<f64> = values.iter().copied().filter(|v| v.is_finite()).collect();
    if sorted.is_empty() {
        return Err("no finite numeric values found for the selected field".into());
    }

    sorted.sort_by(f64::total_cmp);
    let min = sorted[0];
    let max = sorted[sorted.len() - 1];
    if (max - min).abs() < f64::EPSILON {
        return Ok(vec![ClassBreak {
            min,
            max,
            color: ramp_color_for(ramp, 0.5),
            label: format!("{min:.3}"),
            category: None,
        }]);
    }

    let edges: Vec<f64> = match method {
        ClassificationMethod::EqualInterval => (0..=n_classes)
            .map(|i| min + (max - min) * (i as f64) / (n_classes as f64))
            .collect(),
        ClassificationMethod::Quantile => {
            let mut e = Vec::with_capacity(n_classes + 1);
            for i in 0..=n_classes {
                let idx =
                    ((sorted.len() - 1) as f64 * (i as f64 / n_classes as f64)).round() as usize;
                let v = sorted[idx.min(sorted.len() - 1)];
                match e.last() {
                    Some(&last) if v <= last && i > 0 && i < n_classes => {}
                    _ => e.push(v),
                }
            }
            if let Some(last) = e.last_mut() {
                *last = max;
            }
            if e.len() < 2 {
                vec![min, max]
            } else {
                e
            }
        }
        ClassificationMethod::Jenks => jenks_edges(&sorted, n_classes),
        ClassificationMethod::StdDev => std_dev_edges(&sorted, n_classes),
        ClassificationMethod::Categorical => {
            return Err("use compute_categorical_breaks for categorical classification".into());
        }
    };

    let seg_count = edges.len().saturating_sub(2).max(1) as f64;
    let breaks = edges
        .windows(2)
        .enumerate()
        .map(|(i, w)| ClassBreak {
            min: w[0],
            max: w[1],
            color: ramp_color_for(ramp, i as f64 / seg_count),
            label: format!("{:.2} – {:.2}", w[0], w[1]),
            category: None,
        })
        .collect();

    Ok(breaks)
}

/// Compute categorical (unique-value) class breaks for any string/number/bool field.
pub fn compute_categorical_breaks(
    fc: &geojson::FeatureCollection,
    field: &str,
    max_classes: usize,
    ramp: &str,
) -> Result<Vec<ClassBreak>, String> {
    let max_classes = max_classes.clamp(2, 16);
    let mut counts: HashMap<String, usize> = HashMap::new();
    for f in &fc.features {
        if let Some(val) = f.properties.as_ref().and_then(|p| p.get(field)) {
            let key = match val {
                serde_json::Value::Null => continue,
                serde_json::Value::String(s) if !s.trim().is_empty() => s.trim().to_string(),
                serde_json::Value::Number(n) => n.to_string(),
                serde_json::Value::Bool(b) => b.to_string(),
                _ => continue,
            };
            *counts.entry(key).or_insert(0) += 1;
        }
    }
    if counts.is_empty() {
        return Err(format!(
            "no non-null categorical values found for '{field}'"
        ));
    }

    let mut ranked: Vec<(String, usize)> = counts.into_iter().collect();
    ranked.sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    ranked.truncate(max_classes);

    let denom = ranked.len().saturating_sub(1).max(1) as f64;
    Ok(ranked
        .into_iter()
        .enumerate()
        .map(|(i, (cat, count))| ClassBreak {
            min: i as f64,
            max: i as f64,
            color: ramp_color_for(ramp, i as f64 / denom),
            label: format!("{cat} ({count})"),
            category: Some(cat),
        })
        .collect())
}

/// Fisher-Jenks Natural Breaks (optimal 1-D k-means dynamic programming).
/// Caps working sample size to 512 quantiles for O(K * N^2) sub-millisecond speed.
fn jenks_edges(sorted: &[f64], k: usize) -> Vec<f64> {
    let min = sorted[0];
    let max = sorted[sorted.len() - 1];
    let data: Vec<f64> = if sorted.len() <= 512 {
        sorted.to_vec()
    } else {
        (0..512)
            .map(|i| {
                let idx = (i * (sorted.len() - 1)) / 511;
                sorted[idx]
            })
            .collect()
    };

    let n = data.len();
    let k = k.min(n).max(2);

    // Prefix sums for O(1) range variance queries.
    let mut pref_sum = vec![0.0; n + 1];
    let mut pref_sq = vec![0.0; n + 1];
    for i in 0..n {
        pref_sum[i + 1] = pref_sum[i] + data[i];
        pref_sq[i + 1] = pref_sq[i] + data[i] * data[i];
    }
    let ssd = |lo: usize, hi: usize| -> f64 {
        let len = (hi - lo) as f64;
        if len <= 1.0 {
            return 0.0;
        }
        let s = pref_sum[hi] - pref_sum[lo];
        let sq = pref_sq[hi] - pref_sq[lo];
        (sq - (s * s) / len).max(0.0)
    };

    let mut dp = vec![vec![f64::INFINITY; n + 1]; k + 1];
    let mut split = vec![vec![0usize; n + 1]; k + 1];

    for (i, slot) in dp[1].iter_mut().enumerate().take(n + 1).skip(1) {
        *slot = ssd(0, i);
    }

    for c in 2..=k {
        for i in c..=n {
            for j in (c - 1)..i {
                let cost = dp[c - 1][j] + ssd(j, i);
                if cost < dp[c][i] {
                    dp[c][i] = cost;
                    split[c][i] = j;
                }
            }
        }
    }

    let mut edges = vec![0.0; k + 1];
    edges[0] = min;
    edges[k] = max;
    let mut idx = n;
    for c in (2..=k).rev() {
        let s = split[c][idx];
        edges[c - 1] = data[s.min(n - 1)];
        idx = s;
    }

    // Deduplicate non-strictly-increasing interior edges.
    let mut deduped = Vec::with_capacity(edges.len());
    for v in edges {
        if deduped.last().is_none_or(|&prev| v > prev) {
            deduped.push(v);
        }
    }
    if let Some(last) = deduped.last_mut() {
        *last = max;
    }
    if deduped.len() < 2 {
        vec![min, max]
    } else {
        deduped
    }
}

/// Standard Deviation class breaks centered around the mean.
fn std_dev_edges(sorted: &[f64], n_classes: usize) -> Vec<f64> {
    let min = sorted[0];
    let max = sorted[sorted.len() - 1];
    let n = sorted.len() as f64;
    let mean = sorted.iter().sum::<f64>() / n;
    let std = (sorted.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n).sqrt();
    if std < f64::EPSILON {
        return vec![min, max];
    }

    let half = n_classes as f64 / 2.0;
    let mut edges = vec![min];
    for i in 1..n_classes {
        let z = (i as f64) - half;
        let v = mean + z * std;
        if v > min && v < max && edges.last().is_none_or(|&prev| v > prev) {
            edges.push(v);
        }
    }
    edges.push(max);
    edges
}

/// Evaluate a named cartographic color ramp at `t` in `[0.0, 1.0]` as normalized RGB `[0..1]`.
pub fn ramp_rgb_f32(ramp: &str, t: f64) -> [f32; 3] {
    let [r, g, b] = ramp_rgb_u8(ramp, t);
    [r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0]
}

/// Evaluate a named color ramp at `t` in `[0.0, 1.0]` as `#rrggbb`.
pub fn ramp_color_for(ramp: &str, t: f64) -> String {
    let [r, g, b] = ramp_rgb_u8(ramp, t);
    format!("#{r:02x}{g:02x}{b:02x}")
}

fn ramp_rgb_u8(ramp: &str, t: f64) -> [u8; 3] {
    const VIRIDIS: [[u8; 3]; 5] = [
        [68, 1, 84],
        [59, 82, 139],
        [33, 145, 140],
        [94, 201, 98],
        [253, 231, 37],
    ];
    const PLASMA: [[u8; 3]; 5] = [
        [13, 8, 135],
        [126, 3, 168],
        [204, 71, 120],
        [248, 149, 64],
        [240, 249, 33],
    ];
    const MAGMA: [[u8; 3]; 5] = [
        [0, 0, 4],
        [81, 18, 124],
        [183, 55, 121],
        [252, 137, 97],
        [252, 253, 191],
    ];
    const CIVIDIS: [[u8; 3]; 5] = [
        [0, 32, 77],
        [65, 77, 107],
        [124, 123, 120],
        [188, 175, 111],
        [253, 234, 69],
    ];
    const BLUES: [[u8; 3]; 5] = [
        [239, 243, 255],
        [189, 215, 231],
        [107, 174, 214],
        [49, 130, 189],
        [8, 81, 156],
    ];
    const SPECTRAL: [[u8; 3]; 5] = [
        [215, 25, 28],
        [253, 174, 97],
        [255, 255, 191],
        [171, 221, 164],
        [43, 131, 186],
    ];
    const RDYLBU: [[u8; 3]; 5] = [
        [215, 48, 39],
        [252, 141, 89],
        [255, 255, 191],
        [145, 191, 219],
        [69, 117, 180],
    ];
    const YLGNBU: [[u8; 3]; 5] = [
        [237, 248, 177],
        [199, 233, 180],
        [127, 205, 187],
        [65, 158, 182],
        [34, 94, 168],
    ];
    const TEAL: [[u8; 3]; 5] = [
        [204, 251, 241],
        [94, 234, 212],
        [20, 184, 166],
        [15, 118, 110],
        [17, 94, 89],
    ];

    let stops = match ramp.trim().to_ascii_lowercase().as_str() {
        "viridis" => &VIRIDIS,
        "plasma" => &PLASMA,
        "magma" => &MAGMA,
        "cividis" => &CIVIDIS,
        "blues" => &BLUES,
        "spectral" => &SPECTRAL,
        "rdylbu" => &RDYLBU,
        "teal" => &TEAL,
        _ => &YLGNBU,
    };

    let t = if t.is_finite() {
        t.clamp(0.0, 1.0)
    } else {
        0.0
    };
    let seg = t * (stops.len() - 1) as f64;
    let i = (seg.floor() as usize).min(stops.len() - 2);
    let local = seg - i as f64;
    let a = stops[i];
    let b = stops[i + 1];

    let mix = |x: u8, y: u8| -> u8 { (x as f64 + (y as f64 - x as f64) * local).round() as u8 };
    [mix(a[0], b[0]), mix(a[1], b[1]), mix(a[2], b[2])]
}
