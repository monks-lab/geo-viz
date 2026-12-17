//! Pure-Rust Coordinate Reference System (CRS) reprojection powered by `proj4rs`.
//!
//! Supports EPSG:4326 (WGS84), EPSG:3857 (Web Mercator), all 120 WGS84 UTM
//! zones (EPSG:32601–32660 North, EPSG:32701–32760 South), NAD83 (4269),
//! ETRS89 (4258), ETRS89 LAEA Europe (3035), ETRS89 UTM (25832/25833),
//! British National Grid (27700), RGF93 Lambert-93 (2154), and raw PROJ4 strings.

use crate::gis::validate::coord_xy;
use geojson::{Feature, FeatureCollection, Geometry, Value as GeoValue};
use proj4rs::proj::Proj;
use proj4rs::transform::transform;
use rayon::prelude::*;

/// Resolve an EPSG identifier (`"EPSG:4326"`, `"4326"`, `"3857"`, `"32633"`, ...)
/// or raw `+proj=...` string into a `proj4rs::Proj`.
pub fn resolve_crs(spec: &str) -> Result<Proj, String> {
    let trimmed = spec.trim();
    if trimmed.is_empty() {
        return Err("CRS specification cannot be empty".into());
    }

    let proj_str = if trimmed.starts_with('+') {
        trimmed.to_string()
    } else {
        let code_str = trimmed
            .strip_prefix("EPSG:")
            .or_else(|| trimmed.strip_prefix("epsg:"))
            .unwrap_or(trimmed);
        let code: u32 = code_str
            .parse()
            .map_err(|_| format!("unsupported CRS '{trimmed}' (use EPSG:<code> or +proj=...)"))?;
        epsg_to_proj4(code)?
    };

    Proj::from_proj_string(&proj_str)
        .map_err(|e| format!("failed to initialize projection '{trimmed}': {e}"))
}

fn epsg_to_proj4(code: u32) -> Result<String, String> {
    match code {
        4326 => Ok("+proj=longlat +datum=WGS84 +no_defs".into()),
        3857 | 900913 => Ok(
            "+proj=merc +a=6378137 +b=6378137 +lat_ts=0 +lon_0=0 +x_0=0 +y_0=0 +k=1 +units=m +no_defs"
                .into(),
        ),
        4269 => Ok("+proj=longlat +datum=NAD83 +no_defs".into()),
        4258 => Ok("+proj=longlat +ellps=GRS80 +no_defs".into()),
        3035 => Ok(
            "+proj=laea +lat_0=52 +lon_0=10 +x_0=4321000 +y_0=3210000 +ellps=GRS80 +units=m +no_defs"
                .into(),
        ),
        2154 => Ok(
            "+proj=lcc +lat_0=46.5 +lon_0=3 +lat_1=49 +lat_2=44 +x_0=700000 +y_0=6600000 +ellps=GRS80 +units=m +no_defs"
                .into(),
        ),
        27700 => Ok(
            "+proj=tmerc +lat_0=49 +lon_0=-2 +k=0.9996012717 +x_0=400000 +y_0=-100000 +ellps=airy +units=m +no_defs"
                .into(),
        ),
        32601..=32660 => {
            let zone = code - 32600;
            Ok(format!(
                "+proj=utm +zone={zone} +datum=WGS84 +units=m +no_defs"
            ))
        }
        32701..=32760 => {
            let zone = code - 32700;
            Ok(format!(
                "+proj=utm +zone={zone} +south +datum=WGS84 +units=m +no_defs"
            ))
        }
        25801..=25860 => {
            let zone = code - 25800;
            Ok(format!(
                "+proj=utm +zone={zone} +ellps=GRS80 +units=m +no_defs"
            ))
        }
        other => Err(format!(
            "EPSG:{other} is not in the built-in registry (supported: 4326, 3857, 32601-32660, 32701-32760, 25801-25860, 4269, 4258, 3035, 2154, 27700, or custom +proj=... string)"
        )),
    }
}

/// Reproject every coordinate of a `FeatureCollection` from `source_epsg` to `target_epsg`.
pub fn reproject_feature_collection(
    fc: &FeatureCollection,
    source_epsg: &str,
    target_epsg: &str,
) -> Result<FeatureCollection, String> {
    let src = resolve_crs(source_epsg)?;
    let dst = resolve_crs(target_epsg)?;
    let src_is_ll = src.is_latlong();
    let dst_is_ll = dst.is_latlong();

    let features: Result<Vec<Feature>, String> = fc
        .features
        .par_iter()
        .map(|f| {
            let geom = match &f.geometry {
                Some(g) => Some(reproject_geometry(g, &src, &dst, src_is_ll, dst_is_ll)?),
                None => None,
            };
            Ok(Feature {
                bbox: None,
                geometry: geom,
                id: f.id.clone(),
                properties: f.properties.clone(),
                foreign_members: f.foreign_members.clone(),
            })
        })
        .collect();

    Ok(FeatureCollection {
        bbox: None,
        features: features?,
        foreign_members: None,
    })
}

fn transform_pos(
    c: &[f64],
    src: &Proj,
    dst: &Proj,
    src_is_ll: bool,
    dst_is_ll: bool,
) -> Result<Vec<f64>, String> {
    let (x_in, y_in) = coord_xy(c).ok_or("invalid coordinate during reprojection")?;
    let mut pt = if src_is_ll {
        (x_in.to_radians(), y_in.to_radians(), 0.0_f64)
    } else {
        (x_in, y_in, 0.0_f64)
    };
    transform(src, dst, &mut pt).map_err(|e| format!("CRS transform failed: {e}"))?;
    let (x_out, y_out) = if dst_is_ll {
        (pt.0.to_degrees(), pt.1.to_degrees())
    } else {
        (pt.0, pt.1)
    };
    if !x_out.is_finite() || !y_out.is_finite() {
        return Err("reprojection yielded non-finite coordinates".into());
    }
    Ok(vec![x_out, y_out])
}

fn reproject_geometry(
    geom: &Geometry,
    src: &Proj,
    dst: &Proj,
    src_is_ll: bool,
    dst_is_ll: bool,
) -> Result<Geometry, String> {
    let val = match &geom.value {
        GeoValue::Point(c) => GeoValue::Point(transform_pos(c, src, dst, src_is_ll, dst_is_ll)?),
        GeoValue::MultiPoint(pts) => GeoValue::MultiPoint(
            pts.iter()
                .map(|c| transform_pos(c, src, dst, src_is_ll, dst_is_ll))
                .collect::<Result<Vec<_>, _>>()?,
        ),
        GeoValue::LineString(pts) => GeoValue::LineString(
            pts.iter()
                .map(|c| transform_pos(c, src, dst, src_is_ll, dst_is_ll))
                .collect::<Result<Vec<_>, _>>()?,
        ),
        GeoValue::MultiLineString(lines) => GeoValue::MultiLineString(
            lines
                .iter()
                .map(|l| {
                    l.iter()
                        .map(|c| transform_pos(c, src, dst, src_is_ll, dst_is_ll))
                        .collect::<Result<Vec<_>, _>>()
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        GeoValue::Polygon(rings) => GeoValue::Polygon(
            rings
                .iter()
                .map(|r| {
                    r.iter()
                        .map(|c| transform_pos(c, src, dst, src_is_ll, dst_is_ll))
                        .collect::<Result<Vec<_>, _>>()
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        GeoValue::MultiPolygon(polys) => GeoValue::MultiPolygon(
            polys
                .iter()
                .map(|poly| {
                    poly.iter()
                        .map(|r| {
                            r.iter()
                                .map(|c| transform_pos(c, src, dst, src_is_ll, dst_is_ll))
                                .collect::<Result<Vec<_>, _>>()
                        })
                        .collect::<Result<Vec<_>, _>>()
                })
                .collect::<Result<Vec<_>, _>>()?,
        ),
        GeoValue::GeometryCollection(geoms) => GeoValue::GeometryCollection(
            geoms
                .iter()
                .map(|g| reproject_geometry(g, src, dst, src_is_ll, dst_is_ll))
                .collect::<Result<Vec<_>, _>>()?,
        ),
    };
    Ok(Geometry::new(val))
}
