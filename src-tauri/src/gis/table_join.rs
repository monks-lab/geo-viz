//! Attribute table joins: attach columns from a standalone CSV to a layer
//! by matching a primary key (`layer[key_field] == csv[csv_key]`).

use crate::gis::validate::{validate_payload_size, MAX_IMPORT_PAYLOAD_BYTES};
use geojson::{Feature, FeatureCollection};
use serde_json::{json, Value as JsonValue};

/// Parse RFC 4180 CSV text using the `csv` crate, stripping UTF-8 BOM if present.
pub fn parse_csv(text: &str) -> Result<(Vec<String>, Vec<Vec<String>>), String> {
    validate_payload_size(text.len(), MAX_IMPORT_PAYLOAD_BYTES, "CSV input")?;
    let cleaned = text.trim_start_matches('\u{feff}');
    if cleaned.trim().is_empty() {
        return Err("CSV is empty (missing header row)".into());
    }

    let mut rdr = csv::ReaderBuilder::new()
        .flexible(false)
        .from_reader(cleaned.as_bytes());

    let header: Vec<String> = rdr
        .headers()
        .map_err(|e| format!("Failed to parse CSV header: {e}"))?
        .iter()
        .map(|h| h.trim().to_string())
        .collect();

    if header.is_empty() {
        return Err("CSV is empty (missing header row)".into());
    }

    let mut records = Vec::new();
    for (idx, rec) in rdr.records().enumerate() {
        let row = rec.map_err(|e| format!("CSV parse error at row {}: {e}", idx + 2))?;
        records.push(row.iter().map(String::from).collect());
    }

    Ok((header, records))
}

/// Join CSV columns onto `fc` features where `fc[key_field] == csv[csv_key]`.
/// Supports distinct column names between the layer (`key_field`) and CSV (`csv_key`).
/// Joined columns are prefixed `join_` to avoid collisions.
pub fn join_csv(
    fc: &FeatureCollection,
    key_field: &str,
    csv_text: &str,
    csv_key: &str,
) -> Result<(FeatureCollection, JsonValue), String> {
    let key_field = key_field.trim();
    let csv_key = csv_key.trim();
    if key_field.is_empty() {
        return Err("layer key_field cannot be empty".into());
    }

    let (header, records) = parse_csv(csv_text)?;
    let csv_idx = header
        .iter()
        .position(|h| h.eq_ignore_ascii_case(csv_key))
        .ok_or_else(|| format!("CSV key column '{csv_key}' not found in header {header:?}"))?;

    // Validate that `key_field` actually exists on at least one layer feature (not in CSV header!).
    let layer_has_key = fc.features.iter().any(|f| {
        f.properties
            .as_ref()
            .is_some_and(|p| p.contains_key(key_field))
    });
    if !fc.features.is_empty() && !layer_has_key {
        return Err(format!(
            "layer key field '{key_field}' not found on any feature in the target layer"
        ));
    }

    // Build lookup: key value -> row index (first occurrence wins).
    let mut lookup: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
    for (i, row) in records.iter().enumerate() {
        if let Some(cell) = row.get(csv_idx) {
            lookup.entry(cell.trim().to_string()).or_insert(i);
        }
    }

    let join_columns: Vec<(usize, &String)> = header
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != csv_idx)
        .collect();

    let mut matched = 0usize;
    let mut out_features = Vec::with_capacity(fc.features.len());
    for feature in &fc.features {
        let mut props = feature.properties.clone().unwrap_or_default();
        let key_value = props.get(key_field).and_then(|v| match v {
            JsonValue::String(s) => Some(s.clone()),
            JsonValue::Number(n) => Some(n.to_string()),
            JsonValue::Bool(b) => Some(b.to_string()),
            JsonValue::Null => None,
            other => Some(other.to_string()),
        });
        if let Some(key) = key_value {
            if let Some(&row_idx) = lookup.get(key.trim()) {
                matched += 1;
                for &(col_pos, col_name) in &join_columns {
                    let raw = records[row_idx]
                        .get(col_pos)
                        .map(String::as_str)
                        .unwrap_or("");
                    let trimmed = raw.trim();
                    let value: JsonValue = if let Ok(i) = trimmed.parse::<i64>() {
                        JsonValue::from(i)
                    } else if let Ok(f) = trimmed.parse::<f64>() {
                        if f.is_finite() {
                            JsonValue::from(f)
                        } else {
                            // Keep strings like "inf" or "nan" as text instead of JSON null.
                            json!(raw)
                        }
                    } else {
                        json!(raw)
                    };
                    props.insert(format!("join_{col_name}"), value);
                }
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

    let unmatched = fc.features.len().saturating_sub(matched);
    Ok((
        FeatureCollection {
            bbox: fc.bbox.clone(),
            features: out_features,
            foreign_members: None,
        },
        json!({
            "key_field": key_field,
            "csv_key": csv_key,
            "joined_columns": join_columns.iter().map(|(_, c)| format!("join_{c}")).collect::<Vec<_>>(),
            "csv_rows": records.len(),
            "matched_features": matched,
            "unmatched_features": unmatched
        }),
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Map};

    fn fc_with_keys() -> FeatureCollection {
        FeatureCollection {
            bbox: None,
            features: (0..3)
                .map(|i| {
                    let mut props = Map::new();
                    props.insert("fid".into(), json!(format!("id-{i}")));
                    Feature {
                        bbox: None,
                        geometry: Some(geojson::Geometry::new(geojson::Value::Point(vec![
                            0.0, i as f64,
                        ]))),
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
    fn test_join_matches_and_prefixes() {
        let csv = "fid,population,label\nid-0,100,alpha\nid-1,200,beta\nid-9,999,ghost\n";
        let (out, summary) = join_csv(&fc_with_keys(), "fid", csv, "fid").unwrap();
        assert_eq!(summary["matched_features"], 2);
        assert_eq!(summary["unmatched_features"], 1);
        let p0 = out.features[0].properties.as_ref().unwrap();
        assert_eq!(p0["join_population"].as_f64().unwrap(), 100.0);
        assert_eq!(p0["join_label"], "alpha");
        assert!(out.features[2]
            .properties
            .as_ref()
            .unwrap()
            .get("join_population")
            .is_none());
    }

    #[test]
    fn test_join_different_key_names_and_bom() {
        let csv = "\u{feff}external_id,score,tag\nid-0,42.5,inf\nid-2,99,ok\n";
        let (out, summary) = join_csv(&fc_with_keys(), "fid", csv, "external_id").unwrap();
        assert_eq!(summary["matched_features"], 2);
        let p0 = out.features[0].properties.as_ref().unwrap();
        assert_eq!(p0["join_score"].as_f64().unwrap(), 42.5);
        assert_eq!(p0["join_tag"], "inf");
    }

    #[test]
    fn test_csv_quoted_fields() {
        let (header, records) = parse_csv("a,b\n\"x,1\",2\n\"say \"\"hi\"\"\",3\n").unwrap();
        assert_eq!(header, vec!["a", "b"]);
        assert_eq!(records[0][0], "x,1");
        assert_eq!(records[1][0], "say \"hi\"");
    }

    #[test]
    fn test_missing_key_errors() {
        let csv = "other,val\nx,1\n";
        assert!(join_csv(&fc_with_keys(), "fid", csv, "fid").is_err());
    }
}
