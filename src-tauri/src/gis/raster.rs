//! Spatial Analyst: hardened pure-Rust GeoTIFF reader (`tiff` crate supporting
//! compressed, tiled, big-endian, LONG-tag, and GDAL_NODATA rasters), true 3×3
//! Horn slope/aspect/hillshade, compiled-AST map algebra, D8 hydrology, zonal
//! statistics, viewshed, elevation profile extraction, and Marching Squares
//! contour generation — accelerated with `rayon`.

use crate::gis::metrics::haversine_distance;
use crate::gis::validate::{
    rings_to_geo_polygon, validate_finite, validate_payload_size, validate_positive_finite,
    MAX_IMPORT_PAYLOAD_BYTES, MAX_RASTER_CELLS, MAX_RASTER_DIM, MAX_RECURSION_DEPTH,
};
use crate::models::{ElevationProfilePoint, ElevationProfileResult};
use geo::{BoundingRect, Contains, Polygon as GeoPolygon};
use rayon::prelude::*;
use serde_json::{json, Value as JsonValue};
use std::io::Cursor;

/// A dense row-major raster grid in geographic cells (north-to-south).
#[derive(Debug, Clone)]
pub struct RasterGrid {
    pub width: usize,
    pub height: usize,
    pub data: Vec<f64>,
    pub nodata: Option<f64>,
    /// Geographic extent: (min_lng, min_lat, max_lng, max_lat).
    pub bbox: (f64, f64, f64, f64),
}

impl RasterGrid {
    pub fn cell_size(&self) -> (f64, f64) {
        (
            (self.bbox.2 - self.bbox.0) / self.width.max(1) as f64,
            (self.bbox.3 - self.bbox.1) / self.height.max(1) as f64,
        )
    }

    /// Physical cell dimensions `(dx_meters, dy_meters)` using proper `.to_radians().cos()`.
    pub fn cell_meters_xy(&self) -> (f64, f64) {
        let (cell_w, cell_h) = self.cell_size();
        let lat_center_rad = ((self.bbox.1 + self.bbox.3) / 2.0).to_radians();
        let dx_m = (cell_w * 111_320.0 * lat_center_rad.cos().abs().max(0.01)).max(1e-6);
        let dy_m = (cell_h * 110_540.0).max(1e-6);
        (dx_m, dy_m)
    }

    /// Return `Some(v)` if `(x, y)` is in-bounds, finite, and not equal to `nodata`.
    #[inline]
    pub fn get(&self, x: usize, y: usize) -> Option<f64> {
        if x >= self.width || y >= self.height {
            return None;
        }
        let v = *self.data.get(y * self.width + x)?;
        if !v.is_finite() {
            return None;
        }
        match self.nodata {
            Some(nd) if nd.is_finite() && (v - nd).abs() <= 1e-9 => None,
            _ => Some(v),
        }
    }

    /// Bilinear interpolation at geographic `(lng, lat)` returning `Option<f64>`.
    pub fn sample_bilinear(&self, lng: f64, lat: f64) -> Option<f64> {
        if self.width == 0 || self.height == 0 {
            return None;
        }
        let (cell_w, cell_h) = self.cell_size();
        let fx = ((lng - self.bbox.0) / cell_w - 0.5).clamp(0.0, (self.width - 1) as f64);
        let fy = ((self.bbox.3 - lat) / cell_h - 0.5).clamp(0.0, (self.height - 1) as f64);
        let x0 = fx.floor() as usize;
        let y0 = fy.floor() as usize;
        let x1 = (x0 + 1).min(self.width - 1);
        let y1 = (y0 + 1).min(self.height - 1);
        let tx = fx - x0 as f64;
        let ty = fy - y0 as f64;

        let z00 = self.get(x0, y0)?;
        let z10 = self.get(x1, y0).unwrap_or(z00);
        let z01 = self.get(x0, y1).unwrap_or(z00);
        let z11 = self.get(x1, y1).unwrap_or(z00);

        let top = z00 * (1.0 - tx) + z10 * tx;
        let bot = z01 * (1.0 - tx) + z11 * tx;
        Some(top * (1.0 - ty) + bot * ty)
    }
}

// ---------------------------------------------------------------------------
// Hardened GeoTIFF reader via `tiff` crate (LZW/Deflate/Tiled/Big-Endian/NoData)
// ---------------------------------------------------------------------------

pub fn parse_geotiff(bytes: &[u8]) -> Result<RasterGrid, String> {
    use tiff::decoder::{Decoder, DecodingResult, Limits};
    use tiff::tags::Tag;

    validate_payload_size(bytes.len(), MAX_IMPORT_PAYLOAD_BYTES, "GeoTIFF payload")?;
    if bytes.len() < 8 {
        return Err("file too small to be a TIFF".into());
    }

    let mut limits = Limits::default();
    limits.decoding_buffer_size = 256 * 1024 * 1024;
    limits.ifd_value_size = 16 * 1024 * 1024;

    let mut decoder = Decoder::new(Cursor::new(bytes))
        .map_err(|e| format!("invalid TIFF file: {e}"))?
        .with_limits(limits);

    let (w_u32, h_u32) = decoder
        .dimensions()
        .map_err(|e| format!("failed to read TIFF dimensions: {e}"))?;
    let width = w_u32 as usize;
    let height = h_u32 as usize;

    if width == 0 || height == 0 {
        return Err("TIFF has zero width or height".into());
    }
    if width > MAX_RASTER_DIM || height > MAX_RASTER_DIM {
        return Err(format!(
            "TIFF dimensions {width}x{height} exceed limit of {MAX_RASTER_DIM}px per side"
        ));
    }
    let total_cells = width
        .checked_mul(height)
        .ok_or("TIFF dimension multiplication overflow")?;
    if total_cells > MAX_RASTER_CELLS {
        return Err(format!(
            "TIFF cell count {total_cells} exceeds maximum of {MAX_RASTER_CELLS}"
        ));
    }

    // Read GeoTIFF spatial reference tags & GDAL_NODATA before decoding pixels.
    let scale = read_tag_f64_vec(&mut decoder, Tag::Unknown(33550));
    let tiepoint = read_tag_f64_vec(&mut decoder, Tag::Unknown(33922));
    let transform = read_tag_f64_vec(&mut decoder, Tag::Unknown(34264));
    let nodata = decoder
        .get_tag_ascii_string(Tag::Unknown(42113))
        .ok()
        .and_then(|s| s.trim_matches('\0').trim().parse::<f64>().ok())
        .filter(|v| v.is_finite());

    let colortype = decoder
        .colortype()
        .map_err(|e| format!("unsupported TIFF color type: {e}"))?;
    let spp = match colortype {
        tiff::ColorType::Gray(_) => 1usize,
        tiff::ColorType::GrayA(_) => 2,
        tiff::ColorType::RGB(_) => 3,
        tiff::ColorType::RGBA(_) => 4,
        other => return Err(format!("unsupported TIFF color type {other:?}")),
    };

    let decoded = decoder
        .read_image()
        .map_err(|e| format!("failed to decode TIFF raster data: {e}"))?;

    let raw_f64: Vec<f64> = match decoded {
        DecodingResult::U8(v) => v.into_iter().map(f64::from).collect(),
        DecodingResult::U16(v) => v.into_iter().map(f64::from).collect(),
        DecodingResult::U32(v) => v.into_iter().map(f64::from).collect(),
        DecodingResult::U64(v) => v.into_iter().map(|x| x as f64).collect(),
        DecodingResult::I8(v) => v.into_iter().map(f64::from).collect(),
        DecodingResult::I16(v) => v.into_iter().map(f64::from).collect(),
        DecodingResult::I32(v) => v.into_iter().map(f64::from).collect(),
        DecodingResult::I64(v) => v.into_iter().map(|x| x as f64).collect(),
        DecodingResult::F32(v) => v.into_iter().map(f64::from).collect(),
        DecodingResult::F64(v) => v,
        DecodingResult::F16(v) => v.into_iter().map(f64::from).collect(),
    };

    // Extract band 0 if multi-band (or validate exact single-band count).
    let data: Vec<f64> = if spp == 1 {
        if raw_f64.len() < total_cells {
            return Err(format!(
                "TIFF pixel data incomplete: expected {total_cells}, got {}",
                raw_f64.len()
            ));
        }
        raw_f64.into_iter().take(total_cells).collect()
    } else {
        if raw_f64.len() < total_cells.saturating_mul(spp) {
            return Err("TIFF multi-band pixel buffer incomplete".into());
        }
        raw_f64.into_iter().step_by(spp).take(total_cells).collect()
    };

    let bbox = if scale.len() >= 2 && tiepoint.len() >= 6 {
        let (ox, oy) = (tiepoint[3], tiepoint[4]);
        (
            ox,
            oy - scale[1] * height as f64,
            ox + scale[0] * width as f64,
            oy,
        )
    } else if transform.len() >= 16 {
        let ox = transform[3];
        let oy = transform[7];
        let sx = transform[0].abs();
        let sy = transform[5].abs();
        (ox, oy - sy * height as f64, ox + sx * width as f64, oy)
    } else {
        (0.0, 0.0, 1.0, 1.0)
    };

    Ok(RasterGrid {
        width,
        height,
        data,
        nodata,
        bbox,
    })
}

fn read_tag_f64_vec(
    decoder: &mut tiff::decoder::Decoder<Cursor<&[u8]>>,
    tag: tiff::tags::Tag,
) -> Vec<f64> {
    decoder.get_tag_f64_vec(tag).unwrap_or_default()
}

// ---------------------------------------------------------------------------
// Surface analysis: True 3x3 Horn's method for Slope, Aspect & Hillshade
// ---------------------------------------------------------------------------

const DEG_TO_RAD: f64 = std::f64::consts::PI / 180.0;

/// Compute Horn's 3x3 weighted finite-difference gradients `(dz/dx_east, dz/dy_north)`
/// at cell `(x, y)` using separate `(dx_m, dy_m)` physical spacing.
#[inline]
fn horn_gradients(
    grid: &RasterGrid,
    x: usize,
    y: usize,
    dx_m: f64,
    dy_m: f64,
) -> Option<(f64, f64)> {
    let e = grid.get(x, y)?;
    let xm = x.saturating_sub(1);
    let xp = (x + 1).min(grid.width - 1);
    let ym = y.saturating_sub(1);
    let yp = (y + 1).min(grid.height - 1);

    // 3x3 window:
    //   a(xm,ym)  b(x,ym)  c(xp,ym)   <- North (row y-1)
    //   d(xm,y)   e(x,y)   f(xp,y)
    //   g(xm,yp)  h(x,yp)  i(xp,yp)   <- South (row y+1)
    let a = grid.get(xm, ym).unwrap_or(e);
    let b = grid.get(x, ym).unwrap_or(e);
    let c = grid.get(xp, ym).unwrap_or(e);
    let d = grid.get(xm, y).unwrap_or(e);
    let f = grid.get(xp, y).unwrap_or(e);
    let g = grid.get(xm, yp).unwrap_or(e);
    let h = grid.get(x, yp).unwrap_or(e);
    let i = grid.get(xp, yp).unwrap_or(e);

    let dz_dx = ((c + 2.0 * f + i) - (a + 2.0 * d + g)) / (8.0 * dx_m);
    // North minus South so +y points North (standard mathematical orientation).
    let dz_dy_north = ((a + 2.0 * b + c) - (g + 2.0 * h + i)) / (8.0 * dy_m);
    Some((dz_dx, dz_dy_north))
}

/// True 3x3 Horn slope in degrees (parallelized with `rayon`).
pub fn slope_degrees(grid: &RasterGrid) -> RasterGrid {
    let (dx_m, dy_m) = grid.cell_meters_xy();
    let w = grid.width;
    let h = grid.height;

    let data: Vec<f64> = (0..h)
        .into_par_iter()
        .flat_map_iter(|y| {
            (0..w).map(move |x| match horn_gradients(grid, x, y, dx_m, dy_m) {
                Some((dzdx, dzdy)) => (dzdx * dzdx + dzdy * dzdy).sqrt().atan().to_degrees(),
                None => f64::NAN,
            })
        })
        .collect();

    RasterGrid {
        width: w,
        height: h,
        data,
        nodata: Some(f64::NAN),
        bbox: grid.bbox,
    }
}

/// True 3x3 Horn downhill aspect in compass degrees `[0, 360)` clockwise from
/// North (`0°=N, 90°=E, 180°=S, 270°=W`); flat cells return `-1.0`.
pub fn aspect_degrees(grid: &RasterGrid) -> RasterGrid {
    let (dx_m, dy_m) = grid.cell_meters_xy();
    let w = grid.width;
    let h = grid.height;

    let data: Vec<f64> = (0..h)
        .into_par_iter()
        .flat_map_iter(|y| {
            (0..w).map(move |x| match horn_gradients(grid, x, y, dx_m, dy_m) {
                Some((dzdx, dzdy_n)) => {
                    if dzdx.abs() < 1e-12 && dzdy_n.abs() < 1e-12 {
                        -1.0 // flat terrain sentinel
                    } else {
                        // Downhill vector is (-dzdx, -dzdy_north).
                        (-dzdx).atan2(-dzdy_n).to_degrees().rem_euclid(360.0)
                    }
                }
                None => f64::NAN,
            })
        })
        .collect();

    RasterGrid {
        width: w,
        height: h,
        data,
        nodata: Some(f64::NAN),
        bbox: grid.bbox,
    }
}

/// Lambertian hillshade (`0.0..=1.0`) from fixed Horn slope & downhill aspect.
pub fn hillshade(grid: &RasterGrid, azimuth_deg: f64, altitude_deg: f64) -> RasterGrid {
    let slope = slope_degrees(grid);
    let aspect = aspect_degrees(grid);
    let zenith = (90.0 - altitude_deg.clamp(0.0, 90.0)) * DEG_TO_RAD;
    let az = azimuth_deg.rem_euclid(360.0) * DEG_TO_RAD;

    let data: Vec<f64> = slope
        .data
        .par_iter()
        .zip(aspect.data.par_iter())
        .map(|(&s_deg, &a_deg)| {
            if !s_deg.is_finite() {
                return f64::NAN;
            }
            if a_deg < 0.0 {
                // Flat cell receives purely vertical zenith illumination.
                return zenith.cos().clamp(0.0, 1.0);
            }
            let s = s_deg.to_radians();
            let a = a_deg.to_radians();
            let shade = zenith.cos() * s.cos() + zenith.sin() * s.sin() * (az - a).cos();
            shade.clamp(0.0, 1.0)
        })
        .collect();

    RasterGrid {
        width: grid.width,
        height: grid.height,
        data,
        nodata: Some(f64::NAN),
        bbox: grid.bbox,
    }
}

// ---------------------------------------------------------------------------
// Map algebra (pre-compiled AST, depth-bounded, supports min(a,b), max(a,b), ...)
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
enum Expr {
    Num(f64),
    VarA,
    VarB,
    Neg(Box<Expr>),
    Add(Box<Expr>, Box<Expr>),
    Sub(Box<Expr>, Box<Expr>),
    Mul(Box<Expr>, Box<Expr>),
    Div(Box<Expr>, Box<Expr>),
    Sqrt(Box<Expr>),
    Abs(Box<Expr>),
    Log(Box<Expr>),
    Sin(Box<Expr>),
    Cos(Box<Expr>),
    Min(Box<Expr>, Box<Expr>),
    Max(Box<Expr>, Box<Expr>),
    Pow(Box<Expr>, Box<Expr>),
}

impl Expr {
    fn uses_b(&self) -> bool {
        match self {
            Expr::VarB => true,
            Expr::Num(_) | Expr::VarA => false,
            Expr::Neg(x)
            | Expr::Sqrt(x)
            | Expr::Abs(x)
            | Expr::Log(x)
            | Expr::Sin(x)
            | Expr::Cos(x) => x.uses_b(),
            Expr::Add(l, r)
            | Expr::Sub(l, r)
            | Expr::Mul(l, r)
            | Expr::Div(l, r)
            | Expr::Min(l, r)
            | Expr::Max(l, r)
            | Expr::Pow(l, r) => l.uses_b() || r.uses_b(),
        }
    }

    fn eval(&self, va: f64, vb: f64) -> f64 {
        match self {
            Expr::Num(n) => *n,
            Expr::VarA => va,
            Expr::VarB => vb,
            Expr::Neg(x) => -x.eval(va, vb),
            Expr::Add(l, r) => l.eval(va, vb) + r.eval(va, vb),
            Expr::Sub(l, r) => l.eval(va, vb) - r.eval(va, vb),
            Expr::Mul(l, r) => l.eval(va, vb) * r.eval(va, vb),
            Expr::Div(l, r) => {
                let denom = r.eval(va, vb);
                if denom.abs() < 1e-15 {
                    f64::NAN
                } else {
                    l.eval(va, vb) / denom
                }
            }
            Expr::Sqrt(x) => {
                let v = x.eval(va, vb);
                if v >= 0.0 {
                    v.sqrt()
                } else {
                    f64::NAN
                }
            }
            Expr::Abs(x) => x.eval(va, vb).abs(),
            Expr::Log(x) => {
                let v = x.eval(va, vb);
                if v > 0.0 {
                    v.ln()
                } else {
                    f64::NAN
                }
            }
            Expr::Sin(x) => x.eval(va, vb).sin(),
            Expr::Cos(x) => x.eval(va, vb).cos(),
            Expr::Min(l, r) => l.eval(va, vb).min(r.eval(va, vb)),
            Expr::Max(l, r) => l.eval(va, vb).max(r.eval(va, vb)),
            Expr::Pow(l, r) => l.eval(va, vb).powf(r.eval(va, vb)),
        }
    }
}

/// Evaluate a map-algebra expression compiled once to an AST and executed in parallel.
pub fn raster_calculator(
    expr: &str,
    a: &RasterGrid,
    b: Option<&RasterGrid>,
) -> Result<RasterGrid, String> {
    if expr.len() > 4096 {
        return Err("expression exceeds maximum length of 4096 characters".into());
    }
    let tokens = tokenize(expr)?;
    let mut parser = ExprParser { tokens, pos: 0 };
    let ast = parser.parse_expr(0)?;
    if parser.pos < parser.tokens.len() {
        return Err(format!(
            "unexpected trailing token '{}' in expression",
            parser.tokens[parser.pos]
        ));
    }

    if ast.uses_b() {
        let Some(rb) = b else {
            return Err("expression uses 'b' but no second raster was provided".into());
        };
        if rb.width != a.width || rb.height != a.height {
            return Err(format!(
                "raster dimensions do not match: a is {}x{}, b is {}x{}",
                a.width, a.height, rb.width, rb.height
            ));
        }
    }

    let n = a.width * a.height;
    let data: Vec<f64> = (0..n)
        .into_par_iter()
        .map(|i| {
            let x = i % a.width;
            let y = i / a.width;
            let Some(va) = a.get(x, y) else {
                return f64::NAN;
            };
            let vb = match b {
                Some(rb) => match rb.get(x, y) {
                    Some(v) => v,
                    None if ast.uses_b() => return f64::NAN,
                    None => 0.0,
                },
                None => 0.0,
            };
            let res = ast.eval(va, vb);
            if res.is_finite() {
                res
            } else {
                f64::NAN
            }
        })
        .collect();

    Ok(RasterGrid {
        width: a.width,
        height: a.height,
        data,
        nodata: Some(f64::NAN),
        bbox: a.bbox,
    })
}

fn tokenize(expr: &str) -> Result<Vec<String>, String> {
    let mut tokens = Vec::new();
    let mut chars = expr.chars().peekable();
    while let Some(&c) = chars.peek() {
        match c {
            ' ' | '\t' | '\r' | '\n' => {
                chars.next();
            }
            '(' | ')' | '+' | '-' | '*' | '/' | ',' | '^' => {
                tokens.push(c.to_string());
                chars.next();
            }
            '0'..='9' | '.' => {
                let mut num = String::new();
                while let Some(&c2) = chars.peek() {
                    if c2.is_ascii_digit() || c2 == '.' {
                        num.push(c2);
                        chars.next();
                    } else {
                        break;
                    }
                }
                tokens.push(num);
            }
            c if c.is_ascii_alphabetic() || c == '_' => {
                let mut id = String::new();
                while let Some(&c2) = chars.peek() {
                    if c2.is_ascii_alphanumeric() || c2 == '_' {
                        id.push(c2);
                        chars.next();
                    } else {
                        break;
                    }
                }
                tokens.push(id.to_lowercase());
            }
            other => return Err(format!("unexpected character '{other}' in expression")),
        }
    }
    if tokens.is_empty() {
        return Err("empty expression".into());
    }
    Ok(tokens)
}

struct ExprParser {
    tokens: Vec<String>,
    pos: usize,
}

impl ExprParser {
    fn peek(&self) -> Option<&str> {
        self.tokens.get(self.pos).map(String::as_str)
    }

    fn expect(&mut self, expected: &str) -> Result<(), String> {
        if self.peek() == Some(expected) {
            self.pos += 1;
            Ok(())
        } else {
            Err(format!("expected '{expected}' in expression"))
        }
    }

    fn parse_expr(&mut self, depth: usize) -> Result<Expr, String> {
        if depth > MAX_RECURSION_DEPTH {
            return Err("expression nesting exceeds maximum depth".into());
        }
        let mut left = self.parse_term(depth + 1)?;
        while matches!(self.peek(), Some("+") | Some("-")) {
            let op = self.tokens[self.pos].clone();
            self.pos += 1;
            let right = self.parse_term(depth + 1)?;
            left = if op == "+" {
                Expr::Add(Box::new(left), Box::new(right))
            } else {
                Expr::Sub(Box::new(left), Box::new(right))
            };
        }
        Ok(left)
    }

    fn parse_term(&mut self, depth: usize) -> Result<Expr, String> {
        let mut left = self.parse_power(depth + 1)?;
        while matches!(self.peek(), Some("*") | Some("/")) {
            let op = self.tokens[self.pos].clone();
            self.pos += 1;
            let right = self.parse_power(depth + 1)?;
            left = if op == "*" {
                Expr::Mul(Box::new(left), Box::new(right))
            } else {
                Expr::Div(Box::new(left), Box::new(right))
            };
        }
        Ok(left)
    }

    fn parse_power(&mut self, depth: usize) -> Result<Expr, String> {
        let base = self.parse_factor(depth + 1)?;
        if self.peek() == Some("^") {
            self.pos += 1;
            let exp = self.parse_power(depth + 1)?;
            Ok(Expr::Pow(Box::new(base), Box::new(exp)))
        } else {
            Ok(base)
        }
    }

    fn parse_unary_arg(&mut self, depth: usize) -> Result<Expr, String> {
        if self.peek() == Some("(") {
            self.pos += 1;
            let v = self.parse_expr(depth + 1)?;
            self.expect(")")?;
            Ok(v)
        } else {
            self.parse_factor(depth + 1)
        }
    }

    fn parse_binary_args(&mut self, depth: usize) -> Result<(Expr, Expr), String> {
        self.expect("(")?;
        let a = self.parse_expr(depth + 1)?;
        self.expect(",")?;
        let b = self.parse_expr(depth + 1)?;
        self.expect(")")?;
        Ok((a, b))
    }

    fn parse_factor(&mut self, depth: usize) -> Result<Expr, String> {
        if depth > MAX_RECURSION_DEPTH {
            return Err("expression nesting exceeds maximum depth".into());
        }
        let token = self
            .peek()
            .ok_or_else(|| "unexpected end of expression".to_string())?
            .to_string();
        self.pos += 1;
        match token.as_str() {
            "(" => {
                let v = self.parse_expr(depth + 1)?;
                self.expect(")")?;
                Ok(v)
            }
            "-" => Ok(Expr::Neg(Box::new(self.parse_factor(depth + 1)?))),
            "+" => self.parse_factor(depth + 1),
            "a" => Ok(Expr::VarA),
            "b" => Ok(Expr::VarB),
            "sqrt" => Ok(Expr::Sqrt(Box::new(self.parse_unary_arg(depth)?))),
            "abs" => Ok(Expr::Abs(Box::new(self.parse_unary_arg(depth)?))),
            "log" | "ln" => Ok(Expr::Log(Box::new(self.parse_unary_arg(depth)?))),
            "sin" => Ok(Expr::Sin(Box::new(self.parse_unary_arg(depth)?))),
            "cos" => Ok(Expr::Cos(Box::new(self.parse_unary_arg(depth)?))),
            "min" => {
                let (l, r) = self.parse_binary_args(depth)?;
                Ok(Expr::Min(Box::new(l), Box::new(r)))
            }
            "max" => {
                let (l, r) = self.parse_binary_args(depth)?;
                Ok(Expr::Max(Box::new(l), Box::new(r)))
            }
            "pow" => {
                let (l, r) = self.parse_binary_args(depth)?;
                Ok(Expr::Pow(Box::new(l), Box::new(r)))
            }
            num => {
                let v: f64 = num
                    .parse()
                    .map_err(|_| format!("unknown token '{num}' in expression"))?;
                if !v.is_finite() {
                    return Err(format!("non-finite constant '{num}' in expression"));
                }
                Ok(Expr::Num(v))
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Hydrology: D8 flow direction & accumulation (NoData-aware, single-pass)
// ---------------------------------------------------------------------------

const D8_DIRS: [(i32, i32, f64); 8] = [
    (0, -1, 1.0),    // N
    (1, -1, 2.0),    // NE
    (1, 0, 4.0),     // E
    (1, 1, 8.0),     // SE
    (0, 1, 16.0),    // S
    (-1, 1, 32.0),   // SW
    (-1, 0, 64.0),   // W
    (-1, -1, 128.0), // NW
];

pub fn d8_flow_direction(grid: &RasterGrid) -> RasterGrid {
    let w = grid.width;
    let h = grid.height;
    let data: Vec<f64> = (0..h)
        .into_par_iter()
        .flat_map_iter(|y| {
            (0..w).map(move |x| {
                let Some(z) = grid.get(x, y) else {
                    return f64::NAN;
                };
                let mut best_drop = 0.0;
                let mut best_code = 0.0;
                for (dx, dy, code) in D8_DIRS {
                    let nx = x as i32 + dx;
                    let ny = y as i32 + dy;
                    if nx < 0 || ny < 0 || nx >= w as i32 || ny >= h as i32 {
                        continue;
                    }
                    if let Some(nz) = grid.get(nx as usize, ny as usize) {
                        let dist = if dx != 0 && dy != 0 {
                            std::f64::consts::SQRT_2
                        } else {
                            1.0
                        };
                        let drop = (z - nz) / dist;
                        if drop > best_drop {
                            best_drop = drop;
                            best_code = code;
                        }
                    }
                }
                best_code
            })
        })
        .collect();

    RasterGrid {
        width: w,
        height: h,
        data,
        nodata: Some(f64::NAN),
        bbox: grid.bbox,
    }
}

/// Flow accumulation reusing a precomputed D8 flow direction grid.
pub fn flow_accumulation_from_dirs(
    grid: &RasterGrid,
    dirs: &RasterGrid,
) -> Result<RasterGrid, String> {
    if grid.width == 0 || grid.height == 0 {
        return Err("raster grid is empty".into());
    }
    let n = grid.width * grid.height;
    let mut order: Vec<usize> = (0..n)
        .filter(|&i| grid.get(i % grid.width, i / grid.width).is_some())
        .collect();
    order.sort_by(|&i, &j| grid.data[j].total_cmp(&grid.data[i]));

    let mut receiver = vec![usize::MAX; n];
    for (i, &code) in dirs.data.iter().enumerate() {
        if !code.is_finite() || code == 0.0 {
            continue;
        }
        let (x, y) = (i % grid.width, i / grid.width);
        for (dx, dy, expected) in D8_DIRS {
            if expected == code {
                let (nx, ny) = (x as i32 + dx, y as i32 + dy);
                if nx >= 0 && ny >= 0 && (nx as usize) < grid.width && (ny as usize) < grid.height {
                    receiver[i] = ny as usize * grid.width + nx as usize;
                }
            }
        }
    }

    let mut acc = vec![f64::NAN; n];
    for &i in &order {
        acc[i] = 1.0;
    }
    for &i in &order {
        let r = receiver[i];
        if r != usize::MAX && acc[r].is_finite() {
            acc[r] += acc[i];
        }
    }

    Ok(RasterGrid {
        width: grid.width,
        height: grid.height,
        data: acc,
        nodata: Some(f64::NAN),
        bbox: grid.bbox,
    })
}

pub fn flow_accumulation(grid: &RasterGrid) -> Result<RasterGrid, String> {
    let dirs = d8_flow_direction(grid);
    flow_accumulation_from_dirs(grid, &dirs)
}

// ---------------------------------------------------------------------------
// Zonal statistics (supports both Polygon & MultiPolygon, NaN-safe)
// ---------------------------------------------------------------------------

pub fn zonal_statistics(
    grid: &RasterGrid,
    polygons: &geojson::FeatureCollection,
) -> Result<(geojson::FeatureCollection, JsonValue), String> {
    if grid.width == 0 || grid.height == 0 {
        return Err("raster grid is empty".into());
    }
    let (cell_w, cell_h) = grid.cell_size();
    let mut out_features = Vec::new();
    let mut zone_count = 0usize;

    for (idx, feature) in polygons.features.iter().enumerate() {
        let geo_polys: Vec<GeoPolygon<f64>> = match feature.geometry.as_ref().map(|g| &g.value) {
            Some(geojson::Value::Polygon(r)) => rings_to_geo_polygon(r).into_iter().collect(),
            Some(geojson::Value::MultiPolygon(ps)) => {
                ps.iter().filter_map(|r| rings_to_geo_polygon(r)).collect()
            }
            _ => continue,
        };
        if geo_polys.is_empty() {
            continue;
        }

        let mut values = Vec::new();
        for poly in &geo_polys {
            let Some(rect) = poly.bounding_rect() else {
                continue;
            };
            let min_x = rect.min().x;
            let max_x = rect.max().x;
            let min_y = rect.min().y;
            let max_y = rect.max().y;

            let x_start =
                (((min_x - grid.bbox.0) / cell_w).floor().max(0.0) as usize).min(grid.width);
            let x_end = (((max_x - grid.bbox.0) / cell_w).ceil().max(0.0) as usize).min(grid.width);
            let y_start =
                (((grid.bbox.3 - max_y) / cell_h).floor().max(0.0) as usize).min(grid.height);
            let y_end =
                (((grid.bbox.3 - min_y) / cell_h).ceil().max(0.0) as usize).min(grid.height);

            for y in y_start..y_end {
                let lat = grid.bbox.3 - cell_h * (y as f64 + 0.5);
                for x in x_start..x_end {
                    let lng = grid.bbox.0 + cell_w * (x as f64 + 0.5);
                    if poly.contains(&geo::Point::new(lng, lat)) {
                        if let Some(v) = grid.get(x, y) {
                            values.push(v);
                        }
                    }
                }
            }
        }
        if values.is_empty() {
            continue;
        }
        values.sort_by(f64::total_cmp);
        let n = values.len();
        let mean = values.iter().sum::<f64>() / n as f64;
        let median = if n % 2 == 1 {
            values[n / 2]
        } else {
            (values[n / 2 - 1] + values[n / 2]) / 2.0
        };
        let std = (values.iter().map(|v| (v - mean).powi(2)).sum::<f64>() / n as f64).sqrt();

        let mut props = feature.properties.clone().unwrap_or_default();
        props.insert("zone_id".into(), json!(idx));
        props.insert("cell_count".into(), json!(n));
        props.insert(
            "zonal_min".into(),
            json!((values[0] * 1000.0).round() / 1000.0),
        );
        props.insert(
            "zonal_max".into(),
            json!((values[n - 1] * 1000.0).round() / 1000.0),
        );
        props.insert("zonal_mean".into(), json!((mean * 1000.0).round() / 1000.0));
        props.insert(
            "zonal_median".into(),
            json!((median * 1000.0).round() / 1000.0),
        );
        props.insert("zonal_std".into(), json!((std * 1000.0).round() / 1000.0));

        let mut freq: std::collections::HashMap<i64, usize> = std::collections::HashMap::new();
        for v in &values {
            *freq.entry((*v * 100.0).round() as i64).or_insert(0) += 1;
        }
        if let Some((maj, _)) = freq.iter().max_by_key(|(_, c)| **c) {
            props.insert("zonal_majority".into(), json!(*maj as f64 / 100.0));
        }
        zone_count += 1;
        out_features.push(geojson::Feature {
            bbox: feature.bbox.clone(),
            geometry: feature.geometry.clone(),
            id: feature.id.clone(),
            properties: Some(props),
            foreign_members: feature.foreign_members.clone(),
        });
    }

    if zone_count == 0 {
        return Err("no polygon overlapped the raster extent".into());
    }
    Ok((
        geojson::FeatureCollection {
            bbox: None,
            features: out_features,
            foreign_members: None,
        },
        json!({ "zones": zone_count, "stats": ["min", "max", "mean", "median", "std", "majority", "count"] }),
    ))
}

// ---------------------------------------------------------------------------
// Viewshed (cos(lat)-corrected, 0-dim guarded, rayon-parallelized)
// ---------------------------------------------------------------------------

pub fn viewshed(grid: &RasterGrid, lng: f64, lat: f64, observer_height_m: f64) -> RasterGrid {
    if grid.width == 0 || grid.height == 0 {
        return grid.clone();
    }
    let (cell_w, cell_h) = grid.cell_size();
    let (dx_m, dy_m) = grid.cell_meters_xy();
    let ox = ((lng - grid.bbox.0) / cell_w)
        .floor()
        .clamp(0.0, (grid.width - 1) as f64) as usize;
    let oy = ((grid.bbox.3 - lat) / cell_h)
        .floor()
        .clamp(0.0, (grid.height - 1) as f64) as usize;
    let observer_z = grid.get(ox, oy).unwrap_or(0.0) + observer_height_m;

    let w = grid.width;
    let h = grid.height;
    let data: Vec<f64> = (0..h)
        .into_par_iter()
        .flat_map_iter(|ty| {
            (0..w).map(move |tx| {
                if (tx, ty) == (ox, oy) || los_visible(grid, ox, oy, observer_z, tx, ty, dx_m, dy_m)
                {
                    1.0
                } else {
                    0.0
                }
            })
        })
        .collect();

    RasterGrid {
        width: w,
        height: h,
        data,
        nodata: None,
        bbox: grid.bbox,
    }
}

#[allow(clippy::too_many_arguments)]
fn los_visible(
    grid: &RasterGrid,
    ox: usize,
    oy: usize,
    observer_z: f64,
    tx: usize,
    ty: usize,
    dx_m: f64,
    dy_m: f64,
) -> bool {
    let Some(target_z) = grid.get(tx, ty) else {
        return false;
    };
    let dx_dist = (tx as f64 - ox as f64) * dx_m;
    let dy_dist = (ty as f64 - oy as f64) * dy_m;
    let dist = (dx_dist * dx_dist + dy_dist * dy_dist).sqrt().max(1e-6);
    let slope_to_target = (target_z - observer_z) / dist;

    let (mut x0, mut y0) = (ox as i64, oy as i64);
    let (x1, y1) = (tx as i64, ty as i64);
    let dx = (x1 - x0).abs();
    let dy = -(y1 - y0).abs();
    let (sx, sy) = (if x0 < x1 { 1 } else { -1 }, if y0 < y1 { 1 } else { -1 });
    let mut err = dx + dy;
    loop {
        if (x0, y0) != (ox as i64, oy as i64) && (x0, y0) != (x1, y1) {
            if let Some(z) = grid.get(x0 as usize, y0 as usize) {
                let ix = (x0 as f64 - ox as f64) * dx_m;
                let iy = (y0 as f64 - oy as f64) * dy_m;
                let id = (ix * ix + iy * iy).sqrt().max(1e-6);
                let sight_z = observer_z + slope_to_target * id;
                if z > sight_z {
                    return false;
                }
            }
        }
        if (x0, y0) == (x1, y1) {
            break;
        }
        let e2 = 2 * err;
        if e2 >= dy {
            err += dy;
            x0 += sx;
        }
        if e2 <= dx {
            err += dx;
            y0 += sy;
        }
    }
    true
}

// ---------------------------------------------------------------------------
// Elevation profile cross-section along a polyline
// ---------------------------------------------------------------------------

pub fn extract_elevation_profile(
    grid: &RasterGrid,
    coords: &[[f64; 2]],
    samples: usize,
) -> Result<ElevationProfileResult, String> {
    if coords.len() < 2 {
        return Err("elevation profile requires at least 2 line vertices".into());
    }
    for &[lng, lat] in coords {
        validate_finite(lng, "profile longitude")?;
        validate_finite(lat, "profile latitude")?;
    }
    let samples = samples.clamp(2, 1000);

    // Build cumulative geodesic distance along the line.
    let mut cum_dist = vec![0.0; coords.len()];
    for i in 1..coords.len() {
        cum_dist[i] = cum_dist[i - 1] + haversine_distance(&coords[i - 1], &coords[i]);
    }
    let total_distance_m = *cum_dist.last().unwrap_or(&0.0);
    if total_distance_m <= 0.0 {
        return Err("elevation profile line has zero length".into());
    }

    let mut points = Vec::with_capacity(samples);
    let mut seg = 0usize;
    for s in 0..samples {
        let target_d = total_distance_m * (s as f64 / (samples - 1) as f64);
        while seg + 1 < coords.len() - 1 && cum_dist[seg + 1] < target_d {
            seg += 1;
        }
        let seg_len = (cum_dist[seg + 1] - cum_dist[seg]).max(1e-9);
        let t = ((target_d - cum_dist[seg]) / seg_len).clamp(0.0, 1.0);
        let lng = coords[seg][0] + (coords[seg + 1][0] - coords[seg][0]) * t;
        let lat = coords[seg][1] + (coords[seg + 1][1] - coords[seg][1]) * t;
        let elev = grid.sample_bilinear(lng, lat).unwrap_or(0.0);
        points.push(ElevationProfilePoint {
            distance_m: (target_d * 10.0).round() / 10.0,
            lng,
            lat,
            elevation: (elev * 100.0).round() / 100.0,
        });
    }

    let min_elevation = points
        .iter()
        .map(|p| p.elevation)
        .fold(f64::INFINITY, f64::min);
    let max_elevation = points
        .iter()
        .map(|p| p.elevation)
        .fold(f64::NEG_INFINITY, f64::max);

    let mut gain = 0.0;
    let mut loss = 0.0;
    for w in points.windows(2) {
        let diff = w[1].elevation - w[0].elevation;
        if diff > 0.0 {
            gain += diff;
        } else {
            loss += -diff;
        }
    }

    Ok(ElevationProfileResult {
        points,
        min_elevation,
        max_elevation,
        total_distance_m: (total_distance_m * 10.0).round() / 10.0,
        elevation_gain_m: (gain * 100.0).round() / 100.0,
        elevation_loss_m: (loss * 100.0).round() / 100.0,
    })
}

// ---------------------------------------------------------------------------
// Marching Squares Contour Line Extraction
// ---------------------------------------------------------------------------

pub fn generate_contours(
    grid: &RasterGrid,
    interval: f64,
) -> Result<(geojson::FeatureCollection, JsonValue), String> {
    let interval = validate_positive_finite(interval, "contour interval")?;
    if grid.width < 2 || grid.height < 2 {
        return Err("raster must be at least 2x2 to generate contours".into());
    }

    let (valid_count, min_z, max_z, _) = grid_summary(grid);
    if valid_count < 4 || (max_z - min_z) < interval * 0.1 {
        return Err(
            "raster elevation range is too small for the requested contour interval".into(),
        );
    }

    let first_level = (min_z / interval).ceil() * interval;
    let mut levels = Vec::new();
    let mut cur = first_level;
    while cur < max_z && levels.len() < 200 {
        levels.push(cur);
        cur += interval;
    }
    if levels.is_empty() {
        levels.push((min_z + max_z) / 2.0);
    }

    let (cell_w, cell_h) = grid.cell_size();
    let w = grid.width;
    let h = grid.height;

    // Extract line segments per contour level in parallel via Marching Squares.
    let features: Vec<geojson::Feature> = levels
        .par_iter()
        .filter_map(|&level| {
            let mut segments: Vec<Vec<Vec<f64>>> = Vec::new();
            for y in 0..(h - 1) {
                for x in 0..(w - 1) {
                    let (Some(z00), Some(z10), Some(z11), Some(z01)) = (
                        grid.get(x, y),
                        grid.get(x + 1, y),
                        grid.get(x + 1, y + 1),
                        grid.get(x, y + 1),
                    ) else {
                        continue;
                    };

                    // Bitmask: bit0=TL(00), bit1=TR(10), bit2=BR(11), bit3=BL(01)
                    let mut mask = 0u8;
                    if z00 >= level {
                        mask |= 1;
                    }
                    if z10 >= level {
                        mask |= 2;
                    }
                    if z11 >= level {
                        mask |= 4;
                    }
                    if z01 >= level {
                        mask |= 8;
                    }
                    if mask == 0 || mask == 15 {
                        continue;
                    }

                    let lng0 = grid.bbox.0 + cell_w * (x as f64 + 0.5);
                    let lng1 = grid.bbox.0 + cell_w * (x as f64 + 1.5);
                    let lat0 = grid.bbox.3 - cell_h * (y as f64 + 0.5);
                    let lat1 = grid.bbox.3 - cell_h * (y as f64 + 1.5);

                    let interp = |a: (f64, f64, f64), b: (f64, f64, f64)| -> Vec<f64> {
                        let denom = b.2 - a.2;
                        let t = if denom.abs() < 1e-12 {
                            0.5
                        } else {
                            ((level - a.2) / denom).clamp(0.0, 1.0)
                        };
                        vec![a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t]
                    };

                    let top = || interp((lng0, lat0, z00), (lng1, lat0, z10));
                    let right = || interp((lng1, lat0, z10), (lng1, lat1, z11));
                    let bottom = || interp((lng0, lat1, z01), (lng1, lat1, z11));
                    let left = || interp((lng0, lat0, z00), (lng0, lat1, z01));

                    let pairs: Vec<(Vec<f64>, Vec<f64>)> = match mask {
                        1 | 14 => vec![(left(), top())],
                        2 | 13 => vec![(top(), right())],
                        3 | 12 => vec![(left(), right())],
                        4 | 11 => vec![(right(), bottom())],
                        5 => {
                            let avg = (z00 + z10 + z11 + z01) * 0.25;
                            if avg >= level {
                                vec![(left(), bottom()), (top(), right())]
                            } else {
                                vec![(left(), top()), (right(), bottom())]
                            }
                        }
                        6 | 9 => vec![(top(), bottom())],
                        7 | 8 => vec![(left(), bottom())],
                        10 => {
                            let avg = (z00 + z10 + z11 + z01) * 0.25;
                            if avg >= level {
                                vec![(left(), top()), (right(), bottom())]
                            } else {
                                vec![(left(), bottom()), (top(), right())]
                            }
                        }
                        _ => vec![],
                    };
                    for (p0, p1) in pairs {
                        segments.push(vec![p0, p1]);
                    }
                }
            }
            if segments.is_empty() {
                return None;
            }
            let is_major = ((level / interval).round() as i64) % 5 == 0;
            let mut props = serde_json::Map::new();
            props.insert("elevation".into(), json!((level * 100.0).round() / 100.0));
            props.insert("is_major".into(), json!(is_major));
            props.insert("segment_count".into(), json!(segments.len()));
            Some(geojson::Feature {
                bbox: None,
                geometry: Some(geojson::Geometry::new(geojson::Value::MultiLineString(
                    segments,
                ))),
                id: None,
                properties: Some(props),
                foreign_members: None,
            })
        })
        .collect();

    let summary = json!({
        "interval": interval,
        "contour_levels": features.len(),
        "min_elevation": (min_z * 100.0).round() / 100.0,
        "max_elevation": (max_z * 100.0).round() / 100.0
    });

    Ok((
        geojson::FeatureCollection {
            bbox: None,
            features,
            foreign_members: None,
        },
        summary,
    ))
}

// ---------------------------------------------------------------------------
// Decimation & summary helpers
// ---------------------------------------------------------------------------

pub fn grid_to_points(
    grid: &RasterGrid,
    value_name: &str,
    max_points: usize,
) -> geojson::FeatureCollection {
    let max_points = max_points.max(1);
    let (cell_w, cell_h) = grid.cell_size();
    let step = ((grid.width * grid.height) as f64 / max_points as f64)
        .sqrt()
        .ceil()
        .max(1.0) as usize;
    let mut features = Vec::new();
    let mut y = 0usize;
    while y < grid.height {
        let mut x = 0usize;
        while x < grid.width {
            if let Some(v) = grid.get(x, y) {
                let lng = grid.bbox.0 + cell_w * (x as f64 + 0.5);
                let lat = grid.bbox.3 - cell_h * (y as f64 + 0.5);
                features.push(geojson::Feature {
                    bbox: None,
                    geometry: Some(geojson::Geometry::new(geojson::Value::Point(vec![
                        lng, lat,
                    ]))),
                    id: None,
                    properties: Some(serde_json::Map::from_iter([(
                        value_name.to_string(),
                        json!((v * 1000.0).round() / 1000.0),
                    )])),
                    foreign_members: None,
                });
            }
            x += step;
        }
        y += step;
    }
    geojson::FeatureCollection {
        bbox: None,
        features,
        foreign_members: None,
    }
}

/// Summary stats of a grid: `(valid_count, min, max, mean)`.
pub fn grid_summary(grid: &RasterGrid) -> (usize, f64, f64, f64) {
    let mut count = 0usize;
    let mut min = f64::INFINITY;
    let mut max = f64::NEG_INFINITY;
    let mut sum = 0.0;
    for y in 0..grid.height {
        for x in 0..grid.width {
            if let Some(v) = grid.get(x, y) {
                count += 1;
                min = min.min(v);
                max = max.max(v);
                sum += v;
            }
        }
    }
    if count == 0 {
        return (0, 0.0, 0.0, 0.0);
    }
    (count, min, max, sum / count as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn synthetic_grid() -> RasterGrid {
        let (w, h) = (8usize, 8usize);
        let mut data = Vec::with_capacity(w * h);
        for y in 0..h {
            for x in 0..w {
                let d = ((x as f64 - 3.5).powi(2) + (y as f64 - 3.5).powi(2)).sqrt();
                data.push((10.0 - d).max(0.0));
            }
        }
        RasterGrid {
            width: w,
            height: h,
            data,
            nodata: None,
            bbox: (0.0, 0.0, 0.08, 0.08),
        }
    }

    fn tiny_tiff(width: u32, height: u32, values: &[u16]) -> Vec<u8> {
        let mut buf: Vec<u8> = Vec::new();
        buf.extend_from_slice(b"II");
        buf.extend_from_slice(&42u16.to_le_bytes());
        buf.extend_from_slice(&8u32.to_le_bytes());
        let entries: Vec<(u16, u16, u32, Vec<u8>)> = vec![
            (256, 3, 1, (width as u16).to_le_bytes().to_vec()),
            (257, 3, 1, (height as u16).to_le_bytes().to_vec()),
            (258, 3, 1, 16u16.to_le_bytes().to_vec()),
            (259, 3, 1, 1u16.to_le_bytes().to_vec()),
            (262, 3, 1, 1u16.to_le_bytes().to_vec()), // PhotometricInterpretation = BlackIsZero
            (273, 4, 1, {
                let strip_off = 8 + 2 + 8 * 12 + 4;
                (strip_off as u32).to_le_bytes().to_vec()
            }),
            (277, 3, 1, 1u16.to_le_bytes().to_vec()),
            (
                279,
                4,
                1,
                ((values.len() * 2) as u32).to_le_bytes().to_vec(),
            ),
        ];
        buf.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        for (tag, typ, count, value) in &entries {
            buf.extend_from_slice(&tag.to_le_bytes());
            buf.extend_from_slice(&typ.to_le_bytes());
            buf.extend_from_slice(&count.to_le_bytes());
            let mut v = value.clone();
            v.resize(4, 0);
            buf.extend_from_slice(&v);
        }
        buf.extend_from_slice(&0u32.to_le_bytes());
        for v in values {
            buf.extend_from_slice(&v.to_le_bytes());
        }
        buf
    }

    #[test]
    fn test_parse_geotiff_roundtrip() {
        let values: Vec<u16> = (0..64).map(|i| (i * 7) as u16).collect();
        let bytes = tiny_tiff(8, 8, &values);
        let grid = parse_geotiff(&bytes).unwrap();
        assert_eq!(grid.width, 8);
        assert_eq!(grid.height, 8);
        assert_eq!(grid.data[5], 35.0);
    }

    #[test]
    fn test_slope_flat_grid_is_zero_and_aspect_downhill() {
        let mut flat = synthetic_grid();
        flat.data = vec![5.0; 64];
        let slope = slope_degrees(&flat);
        assert!(slope.data.iter().all(|&s| s.abs() < 1e-9));
        let asp_flat = aspect_degrees(&flat);
        assert!(asp_flat.data.iter().all(|&a| (a + 1.0).abs() < 1e-9));

        // Ramp descending toward East (x increases -> z decreases): aspect must be ~90 deg (East)!
        let mut ramp_east = synthetic_grid();
        for y in 0..8 {
            for x in 0..8 {
                ramp_east.data[y * 8 + x] = 100.0 - x as f64 * 10.0;
            }
        }
        let asp_e = aspect_degrees(&ramp_east);
        assert!((asp_e.get(4, 4).unwrap() - 90.0).abs() < 1e-6);

        // Ramp descending toward North (y=0 north is lowest, y=7 south is highest): aspect must be ~0 deg (North)!
        let mut ramp_north = synthetic_grid();
        for y in 0..8 {
            for x in 0..8 {
                ramp_north.data[y * 8 + x] = y as f64 * 10.0;
            }
        }
        let asp_n = aspect_degrees(&ramp_north);
        let a_n = asp_n.get(4, 4).unwrap();
        assert!(a_n < 1e-6 || (a_n - 360.0).abs() < 1e-6);
    }

    #[test]
    fn test_hillshade_range() {
        let shade = hillshade(&synthetic_grid(), 315.0, 45.0);
        assert!(shade.data.iter().all(|&v| (0.0..=1.0).contains(&v)));
    }

    #[test]
    fn test_calculator_arithmetic_and_min_max() {
        let grid = synthetic_grid();
        let doubled = raster_calculator("a * 2 + 1", &grid, None).unwrap();
        assert!((doubled.data[0] - (grid.data[0] * 2.0 + 1.0)).abs() < 1e-9);
        let sq = raster_calculator("sqrt(a)", &grid, None).unwrap();
        assert!((sq.data[10] - grid.data[10].sqrt()).abs() < 1e-9);
        let clamped = raster_calculator("min(max(a, 5), 8)", &grid, None).unwrap();
        assert!(clamped.data.iter().all(|&v| (5.0..=8.0).contains(&v)));
    }

    #[test]
    fn test_calculator_two_rasters_and_div_zero() {
        let a = synthetic_grid();
        let mut b = a.clone();
        b.data = vec![2.0; 64];
        let out = raster_calculator("a / b", &a, Some(&b)).unwrap();
        assert!((out.data[3] - a.data[3] / 2.0).abs() < 1e-9);
        let z = raster_calculator("a / (b - b)", &a, Some(&b)).unwrap();
        assert!(z.data[0].is_nan());
    }

    #[test]
    fn test_flow_accumulation_pit_collects_everything() {
        let mut grid = synthetic_grid();
        for y in 0..grid.height {
            for x in 0..grid.width {
                let i = y * grid.width + x;
                let d = ((x as f64 - 3.5).powi(2) + (y as f64 - 3.5).powi(2)).sqrt();
                grid.data[i] = d + x as f64 * 1e-3 + y as f64 * 1e-4;
            }
        }
        let acc = flow_accumulation(&grid).unwrap();
        let center = 3 * 8 + 3;
        let (_, _, max, _) = grid_summary(&acc);
        assert!((acc.data[center] - max).abs() < 1e-9);
        assert!(acc.data[center] >= 60.0);
    }

    #[test]
    fn test_contours_and_elevation_profile() {
        let grid = synthetic_grid();
        let (fc, summary) = generate_contours(&grid, 2.0).unwrap();
        assert!(!fc.features.is_empty());
        assert!(summary["contour_levels"].as_u64().unwrap() >= 2);

        let prof = extract_elevation_profile(&grid, &[[0.01, 0.04], [0.07, 0.04]], 20).unwrap();
        assert_eq!(prof.points.len(), 20);
        assert!(prof.total_distance_m > 5000.0);
        assert!(prof.max_elevation > prof.min_elevation);
    }

    #[test]
    fn test_zonal_statistics() {
        let grid = synthetic_grid();
        let poly = geojson::FeatureCollection {
            bbox: None,
            features: vec![geojson::Feature {
                bbox: None,
                geometry: Some(geojson::Geometry::new(geojson::Value::Polygon(vec![vec![
                    vec![0.01, 0.01],
                    vec![0.07, 0.01],
                    vec![0.07, 0.07],
                    vec![0.01, 0.07],
                    vec![0.01, 0.01],
                ]]))),
                id: None,
                properties: None,
                foreign_members: None,
            }],
            foreign_members: None,
        };
        let (out, summary) = zonal_statistics(&grid, &poly).unwrap();
        assert_eq!(summary["zones"], 1);
        let props = out.features[0].properties.as_ref().unwrap();
        assert!(props["cell_count"].as_u64().unwrap() > 4);
        assert!(props["zonal_max"].as_f64().unwrap() > props["zonal_min"].as_f64().unwrap());
    }

    #[test]
    fn test_viewshed_observer_sees_flat_ground() {
        let mut grid = synthetic_grid();
        grid.data = vec![1.0; 64];
        let vs = viewshed(&grid, 0.04, 0.04, 5.0);
        assert_eq!(vs.data.iter().filter(|&&v| v == 1.0).count(), 64);
    }
}
