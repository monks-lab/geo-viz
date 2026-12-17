//! GPX (GPS Exchange) ingestion and GeoJSON->GPX export.

use super::parser::{analyze_feature_collection, ParsedGeoData};
use super::validate::{coord_xy, validate_payload_size, MAX_IMPORT_PAYLOAD_BYTES};
use super::xml_tree::{parse_document, XmlElement};
use geojson::{Feature, FeatureCollection, Geometry, Value as GeoValue};
use serde_json::{Map, Value as JsonValue};

pub fn parse_gpx_str(xml: &str) -> Result<ParsedGeoData, String> {
    validate_payload_size(xml.len(), MAX_IMPORT_PAYLOAD_BYTES, "GPX document")?;
    let roots = parse_document(xml)?;
    let mut features = Vec::new();

    for root in &roots {
        collect(root, &mut features);
    }

    if features.is_empty() {
        return Err("no waypoints, tracks or routes found in GPX".into());
    }
    analyze_feature_collection(FeatureCollection {
        bbox: None,
        features,
        foreign_members: None,
    })
}

/// Export a GeoJSON `FeatureCollection` into a GPX 1.1 XML document.
pub fn geojson_to_gpx(fc: &FeatureCollection) -> Result<String, String> {
    let mut out = String::from(
        "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<gpx version=\"1.1\" creator=\"GeoViz Studio\" xmlns=\"http://www.topografix.com/GPX/1/1\">\n",
    );
    let mut emitted = 0usize;

    for (idx, feature) in fc.features.iter().enumerate() {
        let Some(ref geom) = feature.geometry else {
            continue;
        };
        let name = feature
            .properties
            .as_ref()
            .and_then(|p| p.get("name"))
            .and_then(|v| v.as_str())
            .map(String::from)
            .unwrap_or_else(|| format!("Feature {}", idx + 1));

        match &geom.value {
            GeoValue::Point(c) => {
                if let Some((lon, lat)) = coord_xy(c) {
                    out.push_str(&format!(
                        "  <wpt lat=\"{lat}\" lon=\"{lon}\"><name>{}</name></wpt>\n",
                        escape_xml(&name)
                    ));
                    emitted += 1;
                }
            }
            GeoValue::MultiPoint(pts) => {
                for (pi, c) in pts.iter().enumerate() {
                    if let Some((lon, lat)) = coord_xy(c) {
                        out.push_str(&format!(
                            "  <wpt lat=\"{lat}\" lon=\"{lon}\"><name>{} #{}</name></wpt>\n",
                            escape_xml(&name),
                            pi + 1
                        ));
                        emitted += 1;
                    }
                }
            }
            GeoValue::LineString(pts) => {
                write_track(&mut out, &name, std::slice::from_ref(pts));
                emitted += 1;
            }
            GeoValue::MultiLineString(lines) => {
                write_track(&mut out, &name, lines);
                emitted += 1;
            }
            GeoValue::Polygon(rings) => {
                if let Some(outer) = rings.first() {
                    write_track(&mut out, &name, std::slice::from_ref(outer));
                    emitted += 1;
                }
            }
            GeoValue::MultiPolygon(polys) => {
                let outer_rings: Vec<Vec<Vec<f64>>> =
                    polys.iter().filter_map(|p| p.first().cloned()).collect();
                if !outer_rings.is_empty() {
                    write_track(&mut out, &name, &outer_rings);
                    emitted += 1;
                }
            }
            GeoValue::GeometryCollection(_) => {}
        }
    }

    if emitted == 0 {
        return Err("no convertible Point/Line/Polygon geometries found for GPX export".into());
    }
    out.push_str("</gpx>\n");
    Ok(out)
}

fn write_track(out: &mut String, name: &str, segments: &[Vec<Vec<f64>>]) {
    out.push_str(&format!("  <trk>\n    <name>{}</name>\n", escape_xml(name)));
    for seg in segments {
        out.push_str("    <trkseg>\n");
        for c in seg {
            if let Some((lon, lat)) = coord_xy(c) {
                out.push_str(&format!("      <trkpt lat=\"{lat}\" lon=\"{lon}\"/>\n"));
            }
        }
        out.push_str("    </trkseg>\n");
    }
    out.push_str("  </trk>\n");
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

fn collect(node: &XmlElement, out: &mut Vec<Feature>) {
    match node.name.as_str() {
        "wpt" => {
            if let Some(f) = point_feature(node) {
                out.push(f);
            }
            return;
        }
        "trk" => {
            for seg in node.children_named("trkseg") {
                let pts = segment_points(seg);
                if pts.len() >= 2 {
                    out.push(line_feature(pts, track_properties(node)));
                }
            }
            return;
        }
        "rte" => {
            let pts = node
                .children_named("rtept")
                .filter_map(point_coord)
                .collect::<Vec<_>>();
            if pts.len() >= 2 {
                out.push(line_feature(pts, route_properties(node)));
            }
            return;
        }
        _ => {}
    }
    for child in &node.children {
        collect(child, out);
    }
}

fn point_feature(wpt: &XmlElement) -> Option<Feature> {
    let coord = point_coord(wpt)?;
    let mut props = common_properties(wpt);
    if let Some(ele) = wpt
        .child("ele")
        .and_then(|c| c.text.trim().parse::<f64>().ok())
        .filter(|v| v.is_finite())
    {
        props.insert("elevation_m".into(), JsonValue::from(ele));
    }
    Some(Feature {
        bbox: None,
        geometry: Some(Geometry::new(GeoValue::Point(coord))),
        id: None,
        properties: Some(props),
        foreign_members: None,
    })
}

fn line_feature(coords: Vec<Vec<f64>>, mut props: Map<String, JsonValue>) -> Feature {
    props
        .entry("gpx_kind".to_string())
        .or_insert_with(|| JsonValue::String("track".into()));
    Feature {
        bbox: None,
        geometry: Some(Geometry::new(GeoValue::LineString(coords))),
        id: None,
        properties: Some(props),
        foreign_members: None,
    }
}

fn track_properties(trk: &XmlElement) -> Map<String, JsonValue> {
    let mut props = common_properties(trk);
    props.insert("gpx_kind".into(), JsonValue::String("track".into()));
    props
}

fn route_properties(rte: &XmlElement) -> Map<String, JsonValue> {
    let mut props = common_properties(rte);
    props.insert("gpx_kind".into(), JsonValue::String("route".into()));
    props
}

fn common_properties(el: &XmlElement) -> Map<String, JsonValue> {
    let mut props = Map::new();
    for tag in ["name", "desc", "sym", "type", "time"] {
        if let Some(v) = el
            .child(tag)
            .map(|c| c.text.clone())
            .filter(|t| !t.is_empty())
        {
            props.insert(tag.to_string(), JsonValue::String(v));
        }
    }
    props
}

fn point_coord(pt: &XmlElement) -> Option<Vec<f64>> {
    let lat: f64 = pt.attr("lat")?.trim().parse().ok()?;
    let lon: f64 = pt.attr("lon")?.trim().parse().ok()?;
    if !lat.is_finite() || !lon.is_finite() {
        return None;
    }
    Some(vec![lon, lat])
}

fn segment_points(seg: &XmlElement) -> Vec<Vec<f64>> {
    seg.children_named("trkpt")
        .filter_map(point_coord)
        .collect()
}
