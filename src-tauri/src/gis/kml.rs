//! KML (`.kml`) and KMZ (`.kmz`, zipped KML) ingestion and GeoJSON->KML export.

use super::parser::{analyze_feature_collection, ParsedGeoData};
use super::validate::{
    coord_xy, ensure_ring_closed, read_bounded_string, validate_payload_size,
    MAX_DECOMPRESSED_BYTES, MAX_IMPORT_PAYLOAD_BYTES, MAX_ZIP_ENTRIES,
};
use super::xml_tree::{parse_document, XmlElement};
use geojson::{Feature, FeatureCollection, Geometry, Value as GeoValue};
use serde_json::{Map, Value as JsonValue};

/// Parse a KML document (raw XML text) into a GeoJSON feature collection.
pub fn parse_kml_str(xml: &str) -> Result<ParsedGeoData, String> {
    validate_payload_size(xml.len(), MAX_IMPORT_PAYLOAD_BYTES, "KML document")?;
    let roots = parse_document(xml)?;
    let mut features = Vec::new();
    for root in &roots {
        collect_placemark_features(root, &mut features);
    }
    if features.is_empty() {
        return Err("no usable <Placemark> geometries found in KML".into());
    }
    analyze_feature_collection(FeatureCollection {
        bbox: None,
        features,
        foreign_members: None,
    })
}

/// Parse a KMZ archive: locate the KML document with ZIP-bomb protections and parse it.
pub fn parse_kmz_bytes(bytes: &[u8]) -> Result<ParsedGeoData, String> {
    validate_payload_size(bytes.len(), MAX_IMPORT_PAYLOAD_BYTES, "KMZ archive")?;
    let cursor = std::io::Cursor::new(bytes);
    let mut zip = zip::ZipArchive::new(cursor).map_err(|e| format!("invalid KMZ archive: {e}"))?;

    if zip.len() > MAX_ZIP_ENTRIES {
        return Err(format!(
            "KMZ archive contains {} entries (maximum {MAX_ZIP_ENTRIES})",
            zip.len()
        ));
    }

    // Prefer doc.kml; otherwise the first non-metadata, non-macOS *.kml entry.
    let mut chosen: Option<String> = None;
    for i in 0..zip.len() {
        let name = zip
            .by_index(i)
            .map_err(|e| format!("corrupt KMZ entry: {e}"))?
            .name()
            .map_err(|e| format!("invalid KMZ entry name: {e}"))?
            .into_owned();
        let lower = name.to_lowercase();
        if !lower.ends_with(".kml")
            || lower.contains("metadata")
            || lower.contains("__macosx")
            || lower.starts_with('.')
            || lower.contains("/.")
            || lower.contains("\\.")
        {
            continue;
        }
        let is_doc_kml = lower == "doc.kml" || lower.ends_with("/doc.kml");
        if is_doc_kml || chosen.is_none() {
            chosen = Some(name);
            if is_doc_kml {
                break;
            }
        }
    }
    let kml_name = chosen.ok_or("KMZ archive contains no .kml document")?;

    let content = {
        let file = zip
            .by_name(&kml_name)
            .map_err(|e| format!("failed to read {kml_name}: {e}"))?;
        read_bounded_string(file, MAX_DECOMPRESSED_BYTES, &kml_name)?
    };
    parse_kml_str(&content)
}

/// Export a GeoJSON `FeatureCollection` into a standards-compliant KML 2.2 document.
pub fn geojson_to_kml(fc: &FeatureCollection) -> Result<String, String> {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<kml xmlns=\"http://www.opengis.net/kml/2.2\">\n<Document>\n",
    );

    for (idx, feature) in fc.features.iter().enumerate() {
        let Some(ref geom) = feature.geometry else {
            continue;
        };
        let geom_xml = geometry_to_kml(&geom.value);
        if geom_xml.is_empty() {
            continue;
        }
        out.push_str("  <Placemark>\n");
        let name = feature
            .properties
            .as_ref()
            .and_then(|p| p.get("name"))
            .and_then(|v| v.as_str())
            .map(String::from)
            .unwrap_or_else(|| format!("Feature {}", idx + 1));
        out.push_str(&format!("    <name>{}</name>\n", escape_xml(&name)));

        if let Some(ref props) = feature.properties {
            if let Some(desc) = props.get("description").and_then(|v| v.as_str()) {
                out.push_str(&format!(
                    "    <description>{}</description>\n",
                    escape_xml(desc)
                ));
            }
            let extra: Vec<(&String, &JsonValue)> = props
                .iter()
                .filter(|(k, _)| k.as_str() != "name" && k.as_str() != "description")
                .collect();
            if !extra.is_empty() {
                out.push_str("    <ExtendedData>\n");
                for (k, v) in extra {
                    let s = match v {
                        JsonValue::String(s) => s.clone(),
                        JsonValue::Null => String::new(),
                        other => other.to_string(),
                    };
                    out.push_str(&format!(
                        "      <Data name=\"{}\"><value>{}</value></Data>\n",
                        escape_xml(k),
                        escape_xml(&s)
                    ));
                }
                out.push_str("    </ExtendedData>\n");
            }
        }
        out.push_str("    ");
        out.push_str(&geom_xml);
        out.push_str("\n  </Placemark>\n");
    }

    out.push_str("</Document>\n</kml>\n");
    Ok(out)
}

fn geometry_to_kml(val: &GeoValue) -> String {
    match val {
        GeoValue::Point(c) => coord_xy(c)
            .map(|(x, y)| format!("<Point><coordinates>{x},{y}</coordinates></Point>"))
            .unwrap_or_default(),
        GeoValue::LineString(pts) => {
            let s = format_kml_coords(pts);
            if s.is_empty() {
                String::new()
            } else {
                format!("<LineString><coordinates>{s}</coordinates></LineString>")
            }
        }
        GeoValue::Polygon(rings) => polygon_to_kml(rings),
        GeoValue::MultiPoint(pts) => {
            let inner: String = pts
                .iter()
                .filter_map(|c| {
                    coord_xy(c)
                        .map(|(x, y)| format!("<Point><coordinates>{x},{y}</coordinates></Point>"))
                })
                .collect();
            if inner.is_empty() {
                String::new()
            } else {
                format!("<MultiGeometry>{inner}</MultiGeometry>")
            }
        }
        GeoValue::MultiLineString(lines) => {
            let inner: String = lines
                .iter()
                .map(|l| format_kml_coords(l))
                .filter(|s| !s.is_empty())
                .map(|s| format!("<LineString><coordinates>{s}</coordinates></LineString>"))
                .collect();
            if inner.is_empty() {
                String::new()
            } else {
                format!("<MultiGeometry>{inner}</MultiGeometry>")
            }
        }
        GeoValue::MultiPolygon(polys) => {
            let inner: String = polys
                .iter()
                .map(|p| polygon_to_kml(p))
                .filter(|s| !s.is_empty())
                .collect();
            if inner.is_empty() {
                String::new()
            } else {
                format!("<MultiGeometry>{inner}</MultiGeometry>")
            }
        }
        GeoValue::GeometryCollection(geoms) => {
            let inner: String = geoms
                .iter()
                .map(|g| geometry_to_kml(&g.value))
                .filter(|s| !s.is_empty())
                .collect();
            if inner.is_empty() {
                String::new()
            } else {
                format!("<MultiGeometry>{inner}</MultiGeometry>")
            }
        }
    }
}

fn polygon_to_kml(rings: &[Vec<Vec<f64>>]) -> String {
    let Some(outer) = rings.first() else {
        return String::new();
    };
    let outer_str = format_kml_coords(outer);
    if outer_str.is_empty() {
        return String::new();
    }
    let mut xml = format!(
        "<Polygon><outerBoundaryIs><LinearRing><coordinates>{outer_str}</coordinates></LinearRing></outerBoundaryIs>"
    );
    for inner in &rings[1..] {
        let s = format_kml_coords(inner);
        if !s.is_empty() {
            xml.push_str(&format!(
                "<innerBoundaryIs><LinearRing><coordinates>{s}</coordinates></LinearRing></innerBoundaryIs>"
            ));
        }
    }
    xml.push_str("</Polygon>");
    xml
}

fn format_kml_coords(pts: &[Vec<f64>]) -> String {
    pts.iter()
        .filter_map(|c| coord_xy(c).map(|(x, y)| format!("{x},{y}")))
        .collect::<Vec<_>>()
        .join(" ")
}

fn escape_xml(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(c),
        }
    }
    out
}

// ---------------------------------------------------------------------------
// Placemark extraction
// ---------------------------------------------------------------------------

fn collect_placemark_features(node: &XmlElement, out: &mut Vec<Feature>) {
    if node.name == "placemark" {
        for feature in placemark_to_features(node) {
            out.push(feature);
        }
        return;
    }
    for child in &node.children {
        collect_placemark_features(child, out);
    }
}

fn placemark_to_features(placemark: &XmlElement) -> Vec<Feature> {
    let properties = extract_properties(placemark);

    let mut geom_elems: Vec<&XmlElement> = Vec::new();
    for name in ["point", "linestring", "polygon", "multigeometry"] {
        let mut found = Vec::new();
        placemark.find_all(name, &mut found);
        geom_elems.extend(found);
    }
    // Keep only outermost geometry elements.
    let geoms: Vec<&XmlElement> = geom_elems
        .iter()
        .copied()
        .filter(|g| !geom_elems.iter().any(|other| is_descendant(other, g)))
        .collect();

    let parsed: Vec<Geometry> = geoms
        .iter()
        .filter_map(|g| element_to_geometry(g))
        .collect();
    if parsed.is_empty() {
        return Vec::new();
    }

    parsed
        .into_iter()
        .map(|geometry| Feature {
            bbox: None,
            geometry: Some(geometry),
            id: None,
            properties: Some(properties.clone()),
            foreign_members: None,
        })
        .collect()
}

fn is_descendant(candidate_parent: &XmlElement, target: &XmlElement) -> bool {
    candidate_parent
        .children
        .iter()
        .any(|c| std::ptr::eq(c, target) || is_descendant(c, target))
}

fn extract_properties(placemark: &XmlElement) -> Map<String, JsonValue> {
    let mut props = Map::new();

    for tag in ["name", "description"] {
        if let Some(el) = placemark.child(tag) {
            if !el.text.is_empty() {
                props.insert(tag.to_string(), JsonValue::String(el.text.clone()));
            }
        }
    }

    // ExtendedData/Data[name]/value AND ExtendedData/SchemaData/SimpleData[name]
    if let Some(extended) = placemark.find_first("extendeddata") {
        let mut data_nodes = Vec::new();
        extended.find_all("data", &mut data_nodes);
        for data in data_nodes {
            if let (Some(key), Some(val_el)) = (data.attr("name"), data.child("value")) {
                props.insert(key.to_string(), parse_typed_value(&val_el.text));
            }
        }

        let mut simple_nodes = Vec::new();
        extended.find_all("simpledata", &mut simple_nodes);
        for sd in simple_nodes {
            if let Some(key) = sd.attr("name") {
                props.insert(key.to_string(), parse_typed_value(&sd.text));
            }
        }
    }

    props
}

fn parse_typed_value(raw: &str) -> JsonValue {
    let trimmed = raw.trim();
    if let Ok(n) = trimmed.parse::<i64>() {
        return JsonValue::from(n);
    }
    if let Ok(f) = trimmed.parse::<f64>() {
        if f.is_finite() {
            return JsonValue::from(f);
        }
    }
    JsonValue::String(raw.to_string())
}

// ---------------------------------------------------------------------------
// Geometry conversion
// ---------------------------------------------------------------------------

fn element_to_geometry(el: &XmlElement) -> Option<Geometry> {
    match el.name.as_str() {
        "point" => {
            let mut coords = coords_list(el)?;
            let first = coords.drain(..1).next()?;
            Some(Geometry::new(GeoValue::Point(first)))
        }
        "linestring" | "linearring" => {
            let pts = coords_list(el)?;
            (pts.len() >= 2).then(|| Geometry::new(GeoValue::LineString(pts)))
        }
        "polygon" => polygon_geometry(el),
        "multigeometry" => {
            let mut parts = Vec::new();
            for child in &el.children {
                if let Some(g) = element_to_geometry(child) {
                    parts.push(g);
                }
            }
            (!parts.is_empty()).then(|| Geometry::new(GeoValue::GeometryCollection(parts)))
        }
        _ => None,
    }
}

fn polygon_geometry(el: &XmlElement) -> Option<Geometry> {
    let mut outer = el
        .children
        .iter()
        .find(|c| c.name == "outerboundaryis")
        .and_then(|o| o.find_first("linearring"))
        .and_then(coords_list)?;
    if outer.len() < 3 {
        return None;
    }
    ensure_ring_closed(&mut outer);
    let mut rings = vec![outer];

    for inner in el.children.iter().filter(|c| c.name == "innerboundaryis") {
        if let Some(mut ring) = inner.find_first("linearring").and_then(coords_list) {
            if ring.len() >= 3 {
                ensure_ring_closed(&mut ring);
                rings.push(ring);
            }
        }
    }

    Some(Geometry::new(GeoValue::Polygon(rings)))
}

/// `<coordinates>lon,lat[,alt] ...</coordinates>` -> list of [lon, lat].
fn coords_list(el: &XmlElement) -> Option<Vec<Vec<f64>>> {
    let coords_el = el.find_first("coordinates")?;
    let pts = parse_coordinates_text(&coords_el.text);
    (!pts.is_empty()).then_some(pts)
}

pub(super) fn parse_coordinates_text(text: &str) -> Vec<Vec<f64>> {
    text.split_whitespace()
        .filter_map(parse_coord_token)
        .collect()
}

fn parse_coord_token(token: &str) -> Option<Vec<f64>> {
    let mut parts = token.split(',');
    let lon: f64 = parts.next()?.trim().parse().ok()?;
    let lat: f64 = parts.next()?.trim().parse().ok()?;
    let _ = parts.next(); // optional altitude
    if !lon.is_finite() || !lat.is_finite() {
        return None;
    }
    Some(vec![lon, lat])
}
