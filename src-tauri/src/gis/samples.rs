//! Built-in 100% offline sample geospatial datasets for instant onboarding,
//! 3D terrain demos, network routing, spatial statistics, and testing.

use geojson::{Feature, FeatureCollection, Geometry, Value as GeoValue};
use serde_json::{json, Map};

type CityRow<'a> = (&'a str, &'a str, &'a str, f64, f64, i64, f64, f64, bool);
type DistrictSpec<'a> = (&'a str, &'a str, usize, usize, i64, f64, f64, f64);

/// 24 major world cities with realistic demographic & economic attributes.
pub fn world_cities_fc() -> FeatureCollection {
    let raw: &[CityRow<'_>] = &[
        (
            "Tokyo", "Japan", "Asia", 139.6917, 35.6895, 37_400_000, 1617.0, 40.0, true,
        ),
        (
            "New York",
            "USA",
            "North America",
            -74.0060,
            40.7128,
            18_804_000,
            1772.0,
            10.0,
            true,
        ),
        (
            "London", "UK", "Europe", -0.1276, 51.5072, 9_541_000, 836.0, 11.0, false,
        ),
        (
            "Paris", "France", "Europe", 2.3522, 48.8566, 11_142_000, 866.0, 35.0, false,
        ),
        (
            "Singapore",
            "Singapore",
            "Asia",
            103.8198,
            1.3521,
            5_918_000,
            467.0,
            15.0,
            true,
        ),
        (
            "Sydney",
            "Australia",
            "Oceania",
            151.2093,
            -33.8688,
            5_367_000,
            360.0,
            19.0,
            true,
        ),
        (
            "San Francisco",
            "USA",
            "North America",
            -122.4194,
            37.7749,
            4_623_000,
            668.0,
            16.0,
            true,
        ),
        (
            "Zurich",
            "Switzerland",
            "Europe",
            8.5417,
            47.3769,
            1_434_000,
            195.0,
            408.0,
            false,
        ),
        (
            "Istanbul", "Turkey", "Europe", 28.9784, 41.0082, 15_636_000, 349.0, 39.0, true,
        ),
        (
            "Cairo", "Egypt", "Africa", 31.2357, 30.0444, 21_750_000, 134.0, 23.0, false,
        ),
        (
            "Mumbai", "India", "Asia", 72.8777, 19.0760, 20_961_000, 310.0, 14.0, true,
        ),
        (
            "Sao Paulo",
            "Brazil",
            "South America",
            -46.6333,
            -23.5505,
            22_430_000,
            430.0,
            760.0,
            false,
        ),
        (
            "Mexico City",
            "Mexico",
            "North America",
            -99.1332,
            19.4326,
            22_085_000,
            411.0,
            2240.0,
            false,
        ),
        (
            "Seoul",
            "South Korea",
            "Asia",
            126.9780,
            37.5665,
            9_976_000,
            779.0,
            38.0,
            false,
        ),
        (
            "Berlin", "Germany", "Europe", 13.4050, 52.5200, 3_677_000, 205.0, 34.0, false,
        ),
        (
            "Toronto",
            "Canada",
            "North America",
            -79.3832,
            43.6532,
            6_313_000,
            412.0,
            76.0,
            false,
        ),
        (
            "Dubai", "UAE", "Asia", 55.2708, 25.2048, 3_549_000, 128.0, 5.0, true,
        ),
        (
            "Lagos", "Nigeria", "Africa", 3.3792, 6.5244, 15_388_000, 136.0, 11.0, true,
        ),
        (
            "Buenos Aires",
            "Argentina",
            "South America",
            -58.3816,
            -34.6037,
            15_370_000,
            315.0,
            25.0,
            true,
        ),
        (
            "Nairobi", "Kenya", "Africa", 36.8219, -1.2921, 5_119_000, 42.0, 1795.0, false,
        ),
        (
            "Dhaka",
            "Bangladesh",
            "Asia",
            90.4125,
            23.8103,
            22_478_000,
            168.0,
            8.0,
            false,
        ),
        (
            "Stockholm",
            "Sweden",
            "Europe",
            18.0686,
            59.3293,
            1_679_000,
            178.0,
            28.0,
            true,
        ),
        (
            "Denver",
            "USA",
            "North America",
            -104.9903,
            39.7392,
            2_963_000,
            245.0,
            1609.0,
            false,
        ),
        (
            "Bogota",
            "Colombia",
            "South America",
            -74.0721,
            4.7110,
            11_344_000,
            160.0,
            2640.0,
            false,
        ),
    ];

    let features = raw
        .iter()
        .enumerate()
        .map(
            |(i, &(name, country, continent, lng, lat, pop, gdp, elev, coastal))| {
                let mut props = Map::new();
                props.insert("city_id".into(), json!(format!("CITY-{:02}", i + 1)));
                props.insert("name".into(), json!(name));
                props.insert("country".into(), json!(country));
                props.insert("continent".into(), json!(continent));
                props.insert("population".into(), json!(pop));
                props.insert("gdp_billion_usd".into(), json!(gdp));
                props.insert("elevation_m".into(), json!(elev));
                props.insert("coastal".into(), json!(coastal));
                Feature {
                    bbox: None,
                    geometry: Some(Geometry::new(GeoValue::Point(vec![lng, lat]))),
                    id: None,
                    properties: Some(props),
                    foreign_members: None,
                }
            },
        )
        .collect();

    FeatureCollection {
        bbox: None,
        features,
        foreign_members: None,
    }
}

/// 12 contiguous metropolitan urban districts ideal for choropleth symbology,
/// 3D building/district extrusion, dissolve by `zone`, and overlay tools.
pub fn urban_districts_fc() -> FeatureCollection {
    let specs: &[DistrictSpec<'_>] = &[
        (
            "Harbor Financial",
            "Commercial",
            0,
            0,
            48_500,
            142.0,
            118_000.0,
            12.0,
        ),
        (
            "Civic Core",
            "Commercial",
            1,
            0,
            62_100,
            168.0,
            105_000.0,
            18.0,
        ),
        (
            "Innovation Quarter",
            "Mixed",
            2,
            0,
            54_800,
            115.0,
            112_000.0,
            24.0,
        ),
        (
            "East Marina",
            "Residential",
            3,
            0,
            39_200,
            64.0,
            96_000.0,
            31.0,
        ),
        ("Old Town West", "Mixed", 0, 1, 71_400, 88.0, 84_000.0, 22.0),
        (
            "Midtown Heights",
            "Commercial",
            1,
            1,
            89_300,
            152.0,
            98_000.0,
            16.0,
        ),
        (
            "University Park",
            "Mixed",
            2,
            1,
            66_900,
            74.0,
            79_000.0,
            38.0,
        ),
        (
            "Bayview Terrace",
            "Residential",
            3,
            1,
            44_600,
            52.0,
            124_000.0,
            42.0,
        ),
        (
            "West Industrial",
            "Industrial",
            0,
            2,
            19_800,
            36.0,
            62_000.0,
            14.0,
        ),
        (
            "North Commons",
            "Residential",
            1,
            2,
            58_200,
            48.0,
            88_000.0,
            46.0,
        ),
        (
            "Botanical Ridge",
            "Parkland",
            2,
            2,
            14_300,
            22.0,
            132_000.0,
            74.0,
        ),
        (
            "Highland Estates",
            "Residential",
            3,
            2,
            31_700,
            38.0,
            145_000.0,
            58.0,
        ),
    ];

    let origin_lng = -122.44;
    let origin_lat = 37.74;
    let dx = 0.018;
    let dy = 0.015;

    let features = specs
        .iter()
        .enumerate()
        .map(
            |(idx, &(name, zone, col, row, pop, height_m, income, green_pct))| {
                let x0 = origin_lng + col as f64 * dx;
                let y0 = origin_lat + row as f64 * dy;
                let x1 = x0 + dx;
                let y1 = y0 + dy;
                let ring = vec![
                    vec![x0, y0],
                    vec![x1, y0],
                    vec![x1, y1],
                    vec![x0, y1],
                    vec![x0, y0],
                ];
                let mut props = Map::new();
                props.insert("district_id".into(), json!(format!("D-{:02}", idx + 1)));
                props.insert("name".into(), json!(name));
                props.insert("zone".into(), json!(zone));
                props.insert("population".into(), json!(pop));
                props.insert("building_height_m".into(), json!(height_m));
                props.insert("median_income_usd".into(), json!(income));
                props.insert("green_cover_pct".into(), json!(green_pct));
                Feature {
                    bbox: None,
                    geometry: Some(Geometry::new(GeoValue::Polygon(vec![ring]))),
                    id: None,
                    properties: Some(props),
                    foreign_members: None,
                }
            },
        )
        .collect();

    FeatureCollection {
        bbox: None,
        features,
        foreign_members: None,
    }
}

/// Connected 5×5 urban road network with diagonal expressway for shortest path,
/// service area isochrones, OD cost matrix, and directional mean analysis.
pub fn road_network_fc() -> FeatureCollection {
    let origin_lng = -122.44;
    let origin_lat = 37.74;
    let step_x = 0.012;
    let step_y = 0.010;
    let mut features = Vec::new();
    let mut seg_id = 1usize;

    let node = |gx: usize, gy: usize| -> Vec<f64> {
        vec![
            origin_lng + gx as f64 * step_x,
            origin_lat + gy as f64 * step_y,
        ]
    };

    // East-West avenues
    for gy in 0..5 {
        for gx in 0..4 {
            let mut props = Map::new();
            props.insert("edge_id".into(), json!(format!("RD-{seg_id:03}")));
            props.insert("name".into(), json!(format!("Avenue {}", gy + 1)));
            props.insert(
                "road_class".into(),
                json!(if gy == 2 { "arterial" } else { "collector" }),
            );
            props.insert("speed_kmh".into(), json!(if gy == 2 { 60 } else { 40 }));
            features.push(Feature {
                bbox: None,
                geometry: Some(Geometry::new(GeoValue::LineString(vec![
                    node(gx, gy),
                    node(gx + 1, gy),
                ]))),
                id: None,
                properties: Some(props),
                foreign_members: None,
            });
            seg_id += 1;
        }
    }

    // North-South streets
    for gx in 0..5 {
        for gy in 0..4 {
            let mut props = Map::new();
            props.insert("edge_id".into(), json!(format!("RD-{seg_id:03}")));
            props.insert("name".into(), json!(format!("Street {}", gx + 1)));
            props.insert(
                "road_class".into(),
                json!(if gx == 2 { "arterial" } else { "local" }),
            );
            props.insert("speed_kmh".into(), json!(if gx == 2 { 55 } else { 35 }));
            features.push(Feature {
                bbox: None,
                geometry: Some(Geometry::new(GeoValue::LineString(vec![
                    node(gx, gy),
                    node(gx, gy + 1),
                ]))),
                id: None,
                properties: Some(props),
                foreign_members: None,
            });
            seg_id += 1;
        }
    }

    // Diagonal expressway
    for k in 0..4 {
        let mut props = Map::new();
        props.insert("edge_id".into(), json!(format!("RD-{seg_id:03}")));
        props.insert("name".into(), json!("Bay Diagonal Expressway"));
        props.insert("road_class".into(), json!("expressway"));
        props.insert("speed_kmh".into(), json!(80));
        features.push(Feature {
            bbox: None,
            geometry: Some(Geometry::new(GeoValue::LineString(vec![
                node(k, k),
                node(k + 1, k + 1),
            ]))),
            id: None,
            properties: Some(props),
            foreign_members: None,
        });
        seg_id += 1;
    }

    FeatureCollection {
        bbox: None,
        features,
        foreign_members: None,
    }
}

/// Build a realistic 64×64 Alpine Massif Float32 GeoTIFF with dual peaks,
/// glacial valley, and proper GeoTIFF `ModelPixelScale` / `ModelTiepoint` tags.
pub fn alpine_dem_geotiff_bytes() -> Vec<u8> {
    let w = 64u32;
    let h = 64u32;
    let min_lng = 7.55_f64;
    let max_lat = 46.65_f64;
    let scale_x = 0.25_f64 / w as f64;
    let scale_y = 0.20_f64 / h as f64;

    let mut pixels: Vec<f32> = Vec::with_capacity((w * h) as usize);
    for y in 0..h {
        let ny = y as f64 / (h - 1) as f64;
        for x in 0..w {
            let nx = x as f64 / (w - 1) as f64;
            // Two Alpine peaks + connecting ridge + glacial river valley
            let peak1 = 2_650.0 * (-(((nx - 0.34).powi(2) + (ny - 0.36).powi(2)) / 0.045)).exp();
            let peak2 = 2_180.0 * (-(((nx - 0.72).powi(2) + (ny - 0.58).powi(2)) / 0.055)).exp();
            let ridge =
                720.0 * (-(((nx - 0.53).powi(2) / 0.14) + ((ny - 0.47).powi(2) / 0.03))).exp();
            let valley = -420.0 * (-(((nx - 0.25 - ny * 0.45).powi(2)) / 0.012)).exp();
            let micro =
                95.0 * (nx * 18.0).sin() * (ny * 15.0).cos() + 45.0 * ((nx + ny) * 28.0).sin();
            let elev = (680.0 + peak1 + peak2 + ridge + valley + micro).max(420.0);
            pixels.push(elev as f32);
        }
    }

    encode_float32_geotiff(w, h, &pixels, min_lng, max_lat, scale_x, scale_y)
}

fn encode_float32_geotiff(
    width: u32,
    height: u32,
    pixels: &[f32],
    origin_lng: f64,
    origin_lat: f64,
    scale_x: f64,
    scale_y: f64,
) -> Vec<u8> {
    // 11 IFD entries (sorted ascending by tag ID per TIFF 6.0 spec)
    let entry_count = 11u16;
    let ifd_start = 8usize;
    let after_ifd = ifd_start + 2 + entry_count as usize * 12 + 4;
    let scale_off = after_ifd; // 3 * f64 = 24 bytes
    let tie_off = scale_off + 24; // 6 * f64 = 48 bytes
    let strip_off = tie_off + 48;
    let strip_bytes = (pixels.len() * 4) as u32;

    let mut buf = Vec::with_capacity(strip_off + strip_bytes as usize);
    buf.extend_from_slice(b"II");
    buf.extend_from_slice(&42u16.to_le_bytes());
    buf.extend_from_slice(&(ifd_start as u32).to_le_bytes());
    buf.extend_from_slice(&entry_count.to_le_bytes());

    let push_entry = |b: &mut Vec<u8>, tag: u16, typ: u16, count: u32, val: [u8; 4]| {
        b.extend_from_slice(&tag.to_le_bytes());
        b.extend_from_slice(&typ.to_le_bytes());
        b.extend_from_slice(&count.to_le_bytes());
        b.extend_from_slice(&val);
    };

    push_entry(&mut buf, 256, 4, 1, width.to_le_bytes()); // ImageWidth (LONG)
    push_entry(&mut buf, 257, 4, 1, height.to_le_bytes()); // ImageLength (LONG)
    push_entry(&mut buf, 258, 3, 1, [32, 0, 0, 0]); // BitsPerSample = 32
    push_entry(&mut buf, 259, 3, 1, [1, 0, 0, 0]); // Compression = None
    push_entry(&mut buf, 262, 3, 1, [1, 0, 0, 0]); // Photometric = BlackIsZero
    push_entry(&mut buf, 273, 4, 1, (strip_off as u32).to_le_bytes()); // StripOffsets
    push_entry(&mut buf, 277, 3, 1, [1, 0, 0, 0]); // SamplesPerPixel = 1
    push_entry(&mut buf, 279, 4, 1, strip_bytes.to_le_bytes()); // StripByteCounts
    push_entry(&mut buf, 339, 3, 1, [3, 0, 0, 0]); // SampleFormat = IEEE float
    push_entry(&mut buf, 33550, 12, 3, (scale_off as u32).to_le_bytes()); // ModelPixelScale
    push_entry(&mut buf, 33922, 12, 6, (tie_off as u32).to_le_bytes()); // ModelTiepoint
    buf.extend_from_slice(&0u32.to_le_bytes()); // next IFD = 0

    for v in [scale_x, scale_y, 0.0_f64] {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    for v in [0.0_f64, 0.0, 0.0, origin_lng, origin_lat, 0.0] {
        buf.extend_from_slice(&v.to_le_bytes());
    }
    for &p in pixels {
        buf.extend_from_slice(&p.to_le_bytes());
    }
    buf
}
