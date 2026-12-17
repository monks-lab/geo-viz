//! Backend attribute table engine: paginated search, numeric-safe sorting,
//! per-column summary statistics, inline feature property editing, and deletion.

use crate::gis::centroid::compute_geom_centroid;
use crate::gis::parser::geometry_type_name;
use crate::gis::validate::geometry_bbox;
use crate::models::{ColumnStats, FeatureColumnInfo, FeatureQueryPage, FeatureTableRow};
use geojson::FeatureCollection;
use serde_json::{Map, Value as JsonValue};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

/// Query a dataset's features with backend search, numeric-safe sorting, and pagination.
pub fn query_dataset_features(
    fc: &FeatureCollection,
    search: Option<&str>,
    sort_by: Option<&str>,
    sort_dir: Option<&str>,
    offset: usize,
    limit: usize,
) -> FeatureQueryPage {
    let total_count = fc.features.len();
    let limit = limit.clamp(1, 2_000);

    // Collect column schema across all features.
    let mut col_types: HashMap<String, String> = HashMap::new();
    for f in &fc.features {
        if let Some(ref props) = f.properties {
            for (k, v) in props {
                let t = match v {
                    JsonValue::Number(_) => "number",
                    JsonValue::String(_) => "string",
                    JsonValue::Bool(_) => "boolean",
                    JsonValue::Array(_) => "array",
                    JsonValue::Object(_) => "object",
                    JsonValue::Null => "null",
                };
                col_types
                    .entry(k.clone())
                    .and_modify(|existing| {
                        if existing == "null" && t != "null" {
                            *existing = t.to_string();
                        }
                    })
                    .or_insert_with(|| t.to_string());
            }
        }
    }
    let mut columns: Vec<FeatureColumnInfo> = col_types
        .into_iter()
        .map(|(name, data_type)| FeatureColumnInfo { name, data_type })
        .collect();
    columns.sort_by(|a, b| a.name.cmp(&b.name));

    let needle = search
        .map(|s| s.trim().to_lowercase())
        .filter(|s| !s.is_empty());

    let mut matched: Vec<usize> = fc
        .features
        .iter()
        .enumerate()
        .filter(|(idx, f)| {
            let Some(ref q) = needle else {
                return true;
            };
            if idx.to_string().contains(q.as_str()) {
                return true;
            }
            if let Some(ref g) = f.geometry {
                if geometry_type_name(&g.value)
                    .to_lowercase()
                    .contains(q.as_str())
                {
                    return true;
                }
            }
            if let Some(ref props) = f.properties {
                for v in props.values() {
                    let s = value_to_search_string(v);
                    if s.to_lowercase().contains(q.as_str()) {
                        return true;
                    }
                }
            }
            false
        })
        .map(|(i, _)| i)
        .collect();

    let filtered_count = matched.len();

    // Numeric-safe sorting (numbers compare numerically, nulls sort last).
    let descending = sort_dir
        .map(|d| d.trim().eq_ignore_ascii_case("desc"))
        .unwrap_or(false);

    if let Some(field) = sort_by.map(str::trim).filter(|s| !s.is_empty()) {
        matched.sort_by(|&a, &b| {
            let ord = if field == "_index" || field == "#" {
                a.cmp(&b)
            } else if field == "_geom_type" {
                let ga = fc.features[a]
                    .geometry
                    .as_ref()
                    .map(|g| geometry_type_name(&g.value))
                    .unwrap_or("");
                let gb = fc.features[b]
                    .geometry
                    .as_ref()
                    .map(|g| geometry_type_name(&g.value))
                    .unwrap_or("");
                ga.cmp(gb)
            } else {
                let va = fc.features[a]
                    .properties
                    .as_ref()
                    .and_then(|p| p.get(field));
                let vb = fc.features[b]
                    .properties
                    .as_ref()
                    .and_then(|p| p.get(field));
                compare_json_values(va, vb)
            };
            if descending {
                ord.reverse()
            } else {
                ord
            }
        });
    } else if descending {
        matched.reverse();
    }

    let rows: Vec<FeatureTableRow> = matched
        .into_iter()
        .skip(offset)
        .take(limit)
        .map(|idx| {
            let f = &fc.features[idx];
            let geom_type = f
                .geometry
                .as_ref()
                .map(|g| geometry_type_name(&g.value).to_string())
                .unwrap_or_else(|| "None".to_string());
            let centroid = f
                .geometry
                .as_ref()
                .and_then(compute_geom_centroid)
                .map(|c| [c[0], c[1]]);
            let bbox = f.geometry.as_ref().and_then(geometry_bbox);
            FeatureTableRow {
                index: idx,
                geom_type,
                centroid,
                bbox,
                properties: f.properties.clone().unwrap_or_default(),
            }
        })
        .collect();

    FeatureQueryPage {
        total_count,
        filtered_count,
        columns,
        rows,
    }
}

/// Compute comprehensive descriptive statistics for a single attribute column.
pub fn compute_column_stats(fc: &FeatureCollection, field: &str) -> Result<ColumnStats, String> {
    let field = field.trim();
    if field.is_empty() {
        return Err("field name cannot be empty".into());
    }
    let count = fc.features.len();
    let mut null_count = 0usize;
    let mut distinct: HashSet<String> = HashSet::new();
    let mut nums: Vec<f64> = Vec::new();

    for f in &fc.features {
        match f.properties.as_ref().and_then(|p| p.get(field)) {
            None | Some(JsonValue::Null) => null_count += 1,
            Some(v) => {
                distinct.insert(value_to_search_string(v));
                match v {
                    JsonValue::Number(n) => {
                        if let Some(x) = n.as_f64().filter(|x| x.is_finite()) {
                            nums.push(x);
                        }
                    }
                    JsonValue::String(s) => {
                        if let Ok(x) = s.trim().parse::<f64>() {
                            if x.is_finite() {
                                nums.push(x);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    let numeric_count = nums.len();
    let (min, max, mean, median, std_dev, sum) = if numeric_count > 0 {
        nums.sort_by(f64::total_cmp);
        let sum_val: f64 = nums.iter().sum();
        let mean_val = sum_val / numeric_count as f64;
        let median_val = if numeric_count % 2 == 1 {
            nums[numeric_count / 2]
        } else {
            (nums[numeric_count / 2 - 1] + nums[numeric_count / 2]) / 2.0
        };
        let var = nums.iter().map(|v| (v - mean_val).powi(2)).sum::<f64>() / numeric_count as f64;
        (
            Some(round4(nums[0])),
            Some(round4(nums[numeric_count - 1])),
            Some(round4(mean_val)),
            Some(round4(median_val)),
            Some(round4(var.sqrt())),
            Some(round4(sum_val)),
        )
    } else {
        (None, None, None, None, None, None)
    };

    Ok(ColumnStats {
        field: field.to_string(),
        count,
        null_count,
        numeric_count,
        distinct_count: distinct.len(),
        min,
        max,
        mean,
        median,
        std_dev,
        sum,
    })
}

/// Update properties of a single feature by index.
pub fn edit_feature_properties(
    mut fc: FeatureCollection,
    feature_index: usize,
    properties: Map<String, JsonValue>,
) -> Result<FeatureCollection, String> {
    let total = fc.features.len();
    let feature = fc
        .features
        .get_mut(feature_index)
        .ok_or_else(|| format!("feature index {feature_index} out of bounds (count = {total})"))?;
    let target = feature.properties.get_or_insert_with(Map::new);
    for (k, v) in properties {
        target.insert(k, v);
    }
    Ok(fc)
}

/// Delete one or more features by 0-based index, ensuring at least 1 feature remains.
pub fn delete_dataset_features(
    mut fc: FeatureCollection,
    feature_indices: &[usize],
) -> Result<FeatureCollection, String> {
    if feature_indices.is_empty() {
        return Err("no feature indices provided".into());
    }
    let to_remove: HashSet<usize> = feature_indices.iter().copied().collect();
    if to_remove.iter().any(|&i| i >= fc.features.len()) {
        return Err("one or more feature indices are out of bounds".into());
    }
    let remaining: Vec<_> = fc
        .features
        .into_iter()
        .enumerate()
        .filter(|(i, _)| !to_remove.contains(i))
        .map(|(_, f)| f)
        .collect();
    if remaining.is_empty() {
        return Err("cannot delete all features from a dataset (delete the layer instead)".into());
    }
    fc.features = remaining;
    Ok(fc)
}

fn round4(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}

fn value_to_search_string(v: &JsonValue) -> String {
    match v {
        JsonValue::String(s) => s.clone(),
        JsonValue::Number(n) => n.to_string(),
        JsonValue::Bool(b) => b.to_string(),
        JsonValue::Null => String::new(),
        other => other.to_string(),
    }
}

fn compare_json_values(a: Option<&JsonValue>, b: Option<&JsonValue>) -> Ordering {
    match (a, b) {
        (None | Some(JsonValue::Null), None | Some(JsonValue::Null)) => Ordering::Equal,
        (None | Some(JsonValue::Null), Some(_)) => Ordering::Greater,
        (Some(_), None | Some(JsonValue::Null)) => Ordering::Less,
        (Some(va), Some(vb)) => {
            if let (Some(na), Some(nb)) = (as_finite_num(va), as_finite_num(vb)) {
                na.total_cmp(&nb)
            } else {
                value_to_search_string(va)
                    .to_lowercase()
                    .cmp(&value_to_search_string(vb).to_lowercase())
            }
        }
    }
}

fn as_finite_num(v: &JsonValue) -> Option<f64> {
    match v {
        JsonValue::Number(n) => n.as_f64().filter(|x| x.is_finite()),
        JsonValue::String(s) => s.trim().parse::<f64>().ok().filter(|x| x.is_finite()),
        _ => None,
    }
}
