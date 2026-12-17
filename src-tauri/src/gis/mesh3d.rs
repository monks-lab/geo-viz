//! 3D Geospatial Mesh Generators (DEM Terrain & Vector Extrusion) producing
//! local-origin, meters-rebased `f32` vertex buffers ready for Three.js
//! `BufferGeometry` with zero floating-point jitter.

use crate::gis::centroid::compute_geom_centroid;
use crate::gis::classification::ramp_rgb_f32;
use crate::gis::raster::{grid_summary, RasterGrid};
use crate::gis::validate::{
    coord_xy, coords_bbox, extract_valid_coords, rings_to_geo_polygon, validate_positive_finite,
};
use crate::models::{ExtrusionMeshResult, ExtrusionPick, TerrainMeshResult};
use geo::TriangulateEarcut;
use geojson::{FeatureCollection, Value as GeoValue};
use serde_json::Value as JsonValue;

const METERS_PER_DEG_LAT: f64 = 111_132.954;

/// Generate a Three.js-ready 3D elevation terrain mesh from a stored `RasterGrid`.
/// Coordinate frame: right-handed Y-up (`+X = East`, `+Y = Elevation`, `+Z = South`),
/// centered at `(0, 0)` horizontally in meters.
pub fn generate_terrain_mesh(
    grid: &RasterGrid,
    max_res: usize,
    vertical_exaggeration: f64,
) -> Result<TerrainMeshResult, String> {
    if grid.width < 2 || grid.height < 2 {
        return Err("raster must be at least 2x2 to build a 3D terrain mesh".into());
    }
    let exag =
        validate_positive_finite(vertical_exaggeration, "vertical_exaggeration")?.clamp(0.05, 50.0);
    let max_res = max_res.clamp(8, 256);

    let (valid_count, min_elev, max_elev, mean_elev) = grid_summary(grid);
    if valid_count == 0 {
        return Err("raster contains no valid finite elevation cells".into());
    }

    // Preserve aspect ratio while capping resolution to `max_res`.
    let scale = (max_res as f64 / grid.width.max(grid.height) as f64).min(1.0);
    let out_w = ((grid.width as f64 * scale).round() as usize).clamp(2, max_res);
    let out_h = ((grid.height as f64 * scale).round() as usize).clamp(2, max_res);

    let (dx_m, dy_m) = grid.cell_meters_xy();
    let width_meters = dx_m * grid.width as f64;
    let height_meters = dy_m * grid.height as f64;
    let elev_span = (max_elev - min_elev).max(1e-6);

    // Sample heights on the output grid via bilinear interpolation.
    let mut heights = vec![min_elev; out_w * out_h];
    for y in 0..out_h {
        let v_frac = y as f64 / (out_h - 1) as f64;
        let lat = grid.bbox.3 - v_frac * (grid.bbox.3 - grid.bbox.1);
        for x in 0..out_w {
            let u_frac = x as f64 / (out_w - 1) as f64;
            let lng = grid.bbox.0 + u_frac * (grid.bbox.2 - grid.bbox.0);
            heights[y * out_w + x] = grid.sample_bilinear(lng, lat).unwrap_or(mean_elev);
        }
    }

    let step_x = width_meters / (out_w - 1) as f64;
    let step_z = height_meters / (out_h - 1) as f64;

    let mut positions = Vec::with_capacity(out_w * out_h * 3);
    let mut normals = Vec::with_capacity(out_w * out_h * 3);
    let mut colors = Vec::with_capacity(out_w * out_h * 3);

    for y in 0..out_h {
        let z_m = (y as f64 / (out_h - 1) as f64 - 0.5) * height_meters;
        for x in 0..out_w {
            let x_m = (x as f64 / (out_w - 1) as f64 - 0.5) * width_meters;
            let elev = heights[y * out_w + x];
            let y_m = (elev - min_elev) * exag;

            positions.push(x_m as f32);
            positions.push(y_m as f32);
            positions.push(z_m as f32);

            // Smooth central-difference vertex normal.
            let xm = x.saturating_sub(1);
            let xp = (x + 1).min(out_w - 1);
            let ym = y.saturating_sub(1);
            let yp = (y + 1).min(out_h - 1);
            let hl = (heights[y * out_w + xm] - min_elev) * exag;
            let hr = (heights[y * out_w + xp] - min_elev) * exag;
            let hu = (heights[ym * out_w + x] - min_elev) * exag;
            let hd = (heights[yp * out_w + x] - min_elev) * exag;

            let dx_span = ((xp - xm).max(1) as f64) * step_x;
            let dz_span = ((yp - ym).max(1) as f64) * step_z;
            let dh_dx = (hr - hl) / dx_span;
            let dh_dz = (hd - hu) / dz_span;
            // Tangent vectors: tx = (1, dh/dx, 0), tz = (0, dh/dz, 1).
            // Normal = tz x tx = (-dh/dx, 1, -dh/dz).
            let nx = -dh_dx;
            let ny = 1.0;
            let nz = -dh_dz;
            let nlen = (nx * nx + ny * ny + nz * nz).sqrt().max(1e-9);
            normals.push((nx / nlen) as f32);
            normals.push((ny / nlen) as f32);
            normals.push((nz / nlen) as f32);

            let t = ((elev - min_elev) / elev_span).clamp(0.0, 1.0);
            let rgb = hypsometric_color(t);
            colors.extend_from_slice(&rgb);
        }
    }

    let mut indices = Vec::with_capacity((out_w - 1) * (out_h - 1) * 6);
    for y in 0..(out_h - 1) {
        for x in 0..(out_w - 1) {
            let tl = (y * out_w + x) as u32;
            let tr = tl + 1;
            let bl = ((y + 1) * out_w + x) as u32;
            let br = bl + 1;
            // Counter-clockwise when viewed from +Y looking down.
            indices.extend_from_slice(&[tl, bl, tr, tr, bl, br]);
        }
    }

    Ok(TerrainMeshResult {
        width: out_w,
        height: out_h,
        positions,
        normals,
        colors,
        indices,
        min_elevation: (min_elev * 100.0).round() / 100.0,
        max_elevation: (max_elev * 100.0).round() / 100.0,
        width_meters: (width_meters * 10.0).round() / 10.0,
        height_meters: (height_meters * 10.0).round() / 10.0,
        bbox: [grid.bbox.0, grid.bbox.1, grid.bbox.2, grid.bbox.3],
    })
}

/// Natural hypsometric terrain palette (lowland forest -> alpine -> granite -> snow).
fn hypsometric_color(t: f64) -> [f32; 3] {
    const STOPS: [[f32; 3]; 6] = [
        [0.12, 0.34, 0.28], // deep valley teal-green
        [0.24, 0.52, 0.30], // montane forest
        [0.54, 0.66, 0.36], // alpine meadow
        [0.65, 0.56, 0.42], // scree / ochre rock
        [0.56, 0.55, 0.57], // granite ridge
        [0.95, 0.97, 0.99], // snow peak
    ];
    let scaled = t.clamp(0.0, 1.0) * (STOPS.len() - 1) as f64;
    let idx = (scaled.floor() as usize).min(STOPS.len() - 2);
    let f = (scaled - idx as f64) as f32;
    let a = STOPS[idx];
    let b = STOPS[idx + 1];
    [
        a[0] + (b[0] - a[0]) * f,
        a[1] + (b[1] - a[1]) * f,
        a[2] + (b[2] - a[2]) * f,
    ]
}

/// Generate a local-origin meters-rebased 3D extrusion mesh from a vector
/// `FeatureCollection` (extruded polygons, hexagonal point spikes, or line walls).
pub fn generate_extrusion_mesh(
    fc: &FeatureCollection,
    height_field: Option<&str>,
    height_scale: f64,
    color_field: Option<&str>,
    ramp: &str,
) -> Result<ExtrusionMeshResult, String> {
    if fc.features.is_empty() {
        return Err("dataset contains no features to extrude".into());
    }
    let height_scale = validate_positive_finite(height_scale, "height_scale")?.clamp(0.05, 50.0);

    let mut all_coords = Vec::new();
    for f in &fc.features {
        if let Some(ref g) = f.geometry {
            extract_valid_coords(g, &mut all_coords);
        }
    }
    let [min_lng, min_lat, max_lng, max_lat] =
        coords_bbox(&all_coords).ok_or("dataset contains no valid coordinates")?;

    let origin_lng = (min_lng + max_lng) / 2.0;
    let origin_lat = (min_lat + max_lat) / 2.0;
    let m_per_deg_lng = 111_320.0 * origin_lat.to_radians().cos().abs().max(0.01);

    let width_m = ((max_lng - min_lng) * m_per_deg_lng).max(100.0);
    let height_m = ((max_lat - min_lat) * METERS_PER_DEG_LAT).max(100.0);
    let max_extent = width_m.max(height_m);
    // Base reference height equals 18% of horizontal extent * height_scale for balanced 3D framing.
    let base_max_height = max_extent * 0.18 * height_scale;
    let point_radius = (max_extent * 0.014).max(15.0);
    let line_half_width = (max_extent * 0.005).max(8.0);

    let h_field = height_field.map(str::trim).filter(|s| !s.is_empty());
    let c_field = color_field
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .or(h_field);

    let extract_num = |f: &geojson::Feature, field: Option<&str>| -> Option<f64> {
        let key = field?;
        f.properties
            .as_ref()?
            .get(key)
            .and_then(|v| match v {
                JsonValue::Number(n) => n.as_f64(),
                JsonValue::String(s) => s.trim().parse::<f64>().ok(),
                _ => None,
            })
            .filter(|v| v.is_finite())
    };

    let h_vals: Vec<Option<f64>> = fc
        .features
        .iter()
        .map(|f| extract_num(f, h_field))
        .collect();
    let c_vals: Vec<Option<f64>> = fc
        .features
        .iter()
        .map(|f| extract_num(f, c_field))
        .collect();

    let (min_val, max_val) = {
        let mut lo = f64::INFINITY;
        let mut hi = f64::NEG_INFINITY;
        for v in h_vals.iter().flatten().chain(c_vals.iter().flatten()) {
            lo = lo.min(*v);
            hi = hi.max(*v);
        }
        if lo.is_finite() && hi.is_finite() {
            (lo, hi)
        } else {
            (0.0, 1.0)
        }
    };
    let val_span = (max_val - min_val).max(1e-9);

    let to_xz = |lng: f64, lat: f64| -> (f64, f64) {
        (
            (lng - origin_lng) * m_per_deg_lng,
            -(lat - origin_lat) * METERS_PER_DEG_LAT, // +Z points South
        )
    };

    let mut positions: Vec<f32> = Vec::new();
    let mut normals: Vec<f32> = Vec::new();
    let mut colors: Vec<f32> = Vec::new();
    let mut indices: Vec<u32> = Vec::new();
    let mut picks: Vec<ExtrusionPick> = Vec::new();

    for (feat_idx, feature) in fc.features.iter().enumerate() {
        let Some(ref geom) = feature.geometry else {
            continue;
        };

        let raw_h = h_vals[feat_idx];
        let raw_c = c_vals[feat_idx];
        let h_norm = raw_h
            .map(|v| ((v - min_val) / val_span).clamp(0.05, 1.0))
            .unwrap_or(0.35);
        let c_norm = raw_c
            .map(|v| ((v - min_val) / val_span).clamp(0.0, 1.0))
            .unwrap_or(h_norm);
        let extrude_h = (h_norm * base_max_height) as f32;
        let rgb = ramp_rgb_f32(ramp, c_norm);

        let start_tri = (indices.len() / 3) as u32;

        match &geom.value {
            GeoValue::Polygon(rings) => {
                extrude_polygon_rings(
                    rings,
                    extrude_h,
                    rgb,
                    &to_xz,
                    &mut positions,
                    &mut normals,
                    &mut colors,
                    &mut indices,
                );
            }
            GeoValue::MultiPolygon(polys) => {
                for rings in polys {
                    extrude_polygon_rings(
                        rings,
                        extrude_h,
                        rgb,
                        &to_xz,
                        &mut positions,
                        &mut normals,
                        &mut colors,
                        &mut indices,
                    );
                }
            }
            GeoValue::Point(c) => {
                if let Some((lng, lat)) = coord_xy(c) {
                    let (cx, cz) = to_xz(lng, lat);
                    emit_hex_prism(
                        cx as f32,
                        cz as f32,
                        point_radius as f32,
                        extrude_h,
                        rgb,
                        &mut positions,
                        &mut normals,
                        &mut colors,
                        &mut indices,
                    );
                }
            }
            GeoValue::MultiPoint(pts) => {
                for c in pts {
                    if let Some((lng, lat)) = coord_xy(c) {
                        let (cx, cz) = to_xz(lng, lat);
                        emit_hex_prism(
                            cx as f32,
                            cz as f32,
                            point_radius as f32,
                            extrude_h,
                            rgb,
                            &mut positions,
                            &mut normals,
                            &mut colors,
                            &mut indices,
                        );
                    }
                }
            }
            GeoValue::LineString(pts) => {
                emit_line_wall(
                    pts,
                    line_half_width,
                    extrude_h * 0.4,
                    rgb,
                    &to_xz,
                    &mut positions,
                    &mut normals,
                    &mut colors,
                    &mut indices,
                );
            }
            GeoValue::MultiLineString(lines) => {
                for l in lines {
                    emit_line_wall(
                        l,
                        line_half_width,
                        extrude_h * 0.4,
                        rgb,
                        &to_xz,
                        &mut positions,
                        &mut normals,
                        &mut colors,
                        &mut indices,
                    );
                }
            }
            GeoValue::GeometryCollection(_) => {}
        }

        let end_tri = (indices.len() / 3) as u32;
        if end_tri > start_tri {
            let centroid = compute_geom_centroid(geom)
                .map(|c| [c[0], c[1]])
                .unwrap_or([origin_lng, origin_lat]);
            let label = feature
                .properties
                .as_ref()
                .and_then(|p| {
                    p.get("name")
                        .or_else(|| p.get("title"))
                        .or_else(|| p.get("label"))
                        .or_else(|| p.get("city"))
                })
                .and_then(|v| v.as_str())
                .map(String::from)
                .unwrap_or_else(|| format!("Feature #{}", feat_idx + 1));

            picks.push(ExtrusionPick {
                feature_index: feat_idx,
                start_triangle: start_tri,
                triangle_count: end_tri - start_tri,
                label,
                value: raw_h.or(raw_c),
                centroid,
            });
        }
    }

    if indices.is_empty() {
        return Err("dataset produced no triangulatable 3D geometry".into());
    }

    Ok(ExtrusionMeshResult {
        positions,
        normals,
        colors,
        indices,
        feature_count: picks.len(),
        min_value: (min_val * 1000.0).round() / 1000.0,
        max_value: (max_val * 1000.0).round() / 1000.0,
        extent_meters: [width_m, height_m],
        origin_lng_lat: [origin_lng, origin_lat],
        feature_picks: picks,
    })
}

#[allow(clippy::too_many_arguments)]
fn extrude_polygon_rings<F: Fn(f64, f64) -> (f64, f64)>(
    rings: &[Vec<Vec<f64>>],
    height: f32,
    rgb: [f32; 3],
    to_xz: &F,
    positions: &mut Vec<f32>,
    normals: &mut Vec<f32>,
    colors: &mut Vec<f32>,
    indices: &mut Vec<u32>,
) {
    let Some(poly) = rings_to_geo_polygon(rings) else {
        return;
    };

    // 1. Triangulate top cap with earcut (supports arbitrary concave polygons + holes!).
    let raw = poly.earcut_triangulation();
    let base_v = (positions.len() / 3) as u32;
    for &[lng, lat] in &raw.vertices {
        let (x, z) = to_xz(lng, lat);
        positions.extend_from_slice(&[x as f32, height, z as f32]);
        normals.extend_from_slice(&[0.0, 1.0, 0.0]);
        colors.extend_from_slice(&rgb);
    }
    for tri in raw.triangle_indices.as_chunks::<3>().0 {
        let (i0, i1, i2) = (
            base_v + tri[0] as u32,
            base_v + tri[1] as u32,
            base_v + tri[2] as u32,
        );
        // Ensure upward (+Y) CCW winding in XZ plane.
        let p0 = &positions[(i0 as usize * 3)..(i0 as usize * 3 + 3)];
        let p1 = &positions[(i1 as usize * 3)..(i1 as usize * 3 + 3)];
        let p2 = &positions[(i2 as usize * 3)..(i2 as usize * 3 + 3)];
        let cross_y = (p1[2] - p0[2]) * (p2[0] - p0[0]) - (p1[0] - p0[0]) * (p2[2] - p0[2]);
        if cross_y >= 0.0 {
            indices.extend_from_slice(&[i0, i1, i2]);
        } else {
            indices.extend_from_slice(&[i0, i2, i1]);
        }
    }

    // 2. Extrude side walls along exterior and interior rings with slightly shaded colors.
    let wall_rgb = [rgb[0] * 0.82, rgb[1] * 0.82, rgb[2] * 0.82];
    for ring in rings {
        let pts: Vec<(f32, f32)> = ring
            .iter()
            .filter_map(|c| coord_xy(c))
            .map(|(lng, lat)| {
                let (x, z) = to_xz(lng, lat);
                (x as f32, z as f32)
            })
            .collect();
        for pair in pts.windows(2) {
            emit_quad_wall(
                pair[0], pair[1], height, wall_rgb, positions, normals, colors, indices,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_quad_wall(
    a: (f32, f32),
    b: (f32, f32),
    height: f32,
    rgb: [f32; 3],
    positions: &mut Vec<f32>,
    normals: &mut Vec<f32>,
    colors: &mut Vec<f32>,
    indices: &mut Vec<u32>,
) {
    let dx = b.0 - a.0;
    let dz = b.1 - a.1;
    let len = (dx * dx + dz * dz).sqrt();
    if len < 1e-6 {
        return;
    }
    let nx = dz / len;
    let nz = -dx / len;
    let base = (positions.len() / 3) as u32;
    positions.extend_from_slice(&[
        a.0, 0.0, a.1, b.0, 0.0, b.1, b.0, height, b.1, a.0, height, a.1,
    ]);
    for _ in 0..4 {
        normals.extend_from_slice(&[nx, 0.0, nz]);
        colors.extend_from_slice(&rgb);
    }
    indices.extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
}

#[allow(clippy::too_many_arguments)]
fn emit_hex_prism(
    cx: f32,
    cz: f32,
    radius: f32,
    height: f32,
    rgb: [f32; 3],
    positions: &mut Vec<f32>,
    normals: &mut Vec<f32>,
    colors: &mut Vec<f32>,
    indices: &mut Vec<u32>,
) {
    let mut ring = [(0.0f32, 0.0f32); 6];
    for (i, slot) in ring.iter_mut().enumerate() {
        let ang = std::f32::consts::TAU * i as f32 / 6.0;
        *slot = (cx + radius * ang.cos(), cz + radius * ang.sin());
    }
    // Top cap fan
    let top_center = (positions.len() / 3) as u32;
    positions.extend_from_slice(&[cx, height, cz]);
    normals.extend_from_slice(&[0.0, 1.0, 0.0]);
    colors.extend_from_slice(&rgb);
    for &(px, pz) in &ring {
        positions.extend_from_slice(&[px, height, pz]);
        normals.extend_from_slice(&[0.0, 1.0, 0.0]);
        colors.extend_from_slice(&rgb);
    }
    for i in 0..6u32 {
        let a = top_center + 1 + i;
        let b = top_center + 1 + ((i + 1) % 6);
        indices.extend_from_slice(&[top_center, b, a]);
    }
    // Side walls
    let wall_rgb = [rgb[0] * 0.8, rgb[1] * 0.8, rgb[2] * 0.8];
    for i in 0..6 {
        let a = ring[i];
        let b = ring[(i + 1) % 6];
        emit_quad_wall(a, b, height, wall_rgb, positions, normals, colors, indices);
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_line_wall<F: Fn(f64, f64) -> (f64, f64)>(
    pts: &[Vec<f64>],
    half_width: f64,
    height: f32,
    rgb: [f32; 3],
    to_xz: &F,
    positions: &mut Vec<f32>,
    normals: &mut Vec<f32>,
    colors: &mut Vec<f32>,
    indices: &mut Vec<u32>,
) {
    let valid: Vec<(f32, f32)> = pts
        .iter()
        .filter_map(|c| coord_xy(c))
        .map(|(lng, lat)| {
            let (x, z) = to_xz(lng, lat);
            (x as f32, z as f32)
        })
        .collect();
    let hw = half_width as f32;
    for pair in valid.windows(2) {
        let (a, b) = (pair[0], pair[1]);
        let dx = b.0 - a.0;
        let dz = b.1 - a.1;
        let len = (dx * dx + dz * dz).sqrt();
        if len < 1e-6 {
            continue;
        }
        let nx = -dz / len * hw;
        let nz = dx / len * hw;
        let p0 = (a.0 + nx, a.1 + nz);
        let p1 = (b.0 + nx, b.1 + nz);
        let p2 = (b.0 - nx, b.1 - nz);
        let p3 = (a.0 - nx, a.1 - nz);
        // Top strip
        let base = (positions.len() / 3) as u32;
        positions.extend_from_slice(&[
            p0.0, height, p0.1, p1.0, height, p1.1, p2.0, height, p2.1, p3.0, height, p3.1,
        ]);
        for _ in 0..4 {
            normals.extend_from_slice(&[0.0, 1.0, 0.0]);
            colors.extend_from_slice(&rgb);
        }
        indices.extend_from_slice(&[base, base + 2, base + 1, base, base + 3, base + 2]);
        let wall_rgb = [rgb[0] * 0.8, rgb[1] * 0.8, rgb[2] * 0.8];
        emit_quad_wall(
            p0, p1, height, wall_rgb, positions, normals, colors, indices,
        );
        emit_quad_wall(
            p2, p3, height, wall_rgb, positions, normals, colors, indices,
        );
    }
}
