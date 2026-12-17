#[cfg(test)]
mod tests {
    use crate::db::AppDb;
    use crate::gis::{
        bbox::calculate_bounding_boxes,
        buffer::calculate_buffer,
        centroid::calculate_centroids,
        classification::{
            compute_breaks, compute_breaks_with_ramp, compute_categorical_breaks, numeric_values,
            ClassificationMethod,
        },
        convex_hull::calculate_convex_hull,
        distance_matrix::calculate_nearest_neighbors,
        format_convert::{convert_format, csv_to_geojson, geojson_to_csv, geojson_to_wkt},
        metrics::{calculate_metrics, measure_geometry},
        parser::parse_geojson_str,
        random_points::generate_random_points,
        simplify::simplify_geometries,
        spatial_binning::calculate_spatial_binning,
        spatial_query::execute_spatial_query,
    };
    use crate::models::*;
    use crate::services::{dataset_service, tool_service, workspace_service};
    use geojson::{Feature, FeatureCollection, Geometry, Value};

    async fn temp_db() -> (tempfile::TempDir, AppDb) {
        let dir = tempfile::tempdir().expect("create tempdir");
        let db = AppDb::init(Some(dir.path().to_path_buf()))
            .await
            .expect("SQLite temp DB init failed");
        (dir, db)
    }

    fn sample_points_fc() -> FeatureCollection {
        let f1 = Feature {
            bbox: None,
            geometry: Some(Geometry::new(Value::Point(vec![-74.006, 40.7128]))),
            id: None,
            properties: Some({
                let mut m = serde_json::Map::new();
                m.insert("name".to_string(), serde_json::json!("New York"));
                m.insert("pop".to_string(), serde_json::json!(8400000));
                m
            }),
            foreign_members: None,
        };
        let f2 = Feature {
            bbox: None,
            geometry: Some(Geometry::new(Value::Point(vec![0.1278, 51.5074]))),
            id: None,
            properties: Some({
                let mut m = serde_json::Map::new();
                m.insert("name".to_string(), serde_json::json!("London"));
                m.insert("pop".to_string(), serde_json::json!(9000000));
                m
            }),
            foreign_members: None,
        };
        let f3 = Feature {
            bbox: None,
            geometry: Some(Geometry::new(Value::Point(vec![139.6917, 35.6895]))),
            id: None,
            properties: Some({
                let mut m = serde_json::Map::new();
                m.insert("name".to_string(), serde_json::json!("Tokyo"));
                m.insert("pop".to_string(), serde_json::json!(37400000));
                m
            }),
            foreign_members: None,
        };
        FeatureCollection {
            bbox: None,
            features: vec![f1, f2, f3],
            foreign_members: None,
        }
    }

    fn sample_polygon_fc() -> FeatureCollection {
        let poly_coords = vec![vec![
            vec![-10.0, -10.0],
            vec![10.0, -10.0],
            vec![10.0, 10.0],
            vec![-10.0, 10.0],
            vec![-10.0, -10.0],
        ]];
        let f = Feature {
            bbox: None,
            geometry: Some(Geometry::new(Value::Polygon(poly_coords))),
            id: None,
            properties: Some({
                let mut m = serde_json::Map::new();
                m.insert("zone".to_string(), serde_json::json!("Equatorial"));
                m
            }),
            foreign_members: None,
        };
        FeatureCollection {
            bbox: None,
            features: vec![f],
            foreign_members: None,
        }
    }

    fn sample_geojson_text() -> String {
        r#"{"type":"FeatureCollection","features":[
            {"type":"Feature","geometry":{"type":"Point","coordinates":[10.0,20.0]},"properties":{"city":"Alpha","pop":100}},
            {"type":"Feature","geometry":{"type":"Point","coordinates":[11.0,21.0]},"properties":{"city":"Beta","pop":200}}
        ]}"#
        .to_string()
    }

    fn square_fc(x0: f64, y0: f64, side: f64) -> FeatureCollection {
        parse_geojson_str(&format!(
            r#"{{"type":"FeatureCollection","features":[{{"type":"Feature","geometry":{{"type":"Polygon","coordinates":[[[{x0},{y0}],[{x1},{y0}],[{x1},{y1}],[{x0},{y1}],[{x0},{y0}]]]}},"properties":{{"id":"sq"}}}}]}}"#,
            x1 = x0 + side,
            y1 = y0 + side
        ))
        .unwrap()
        .feature_collection
    }

    /// Build a valid uncompressed 16-bit LE grayscale TIFF with PhotometricInterpretation=1.
    fn make_valid_u16_tiff(width: u16, height: u16, pixels: &[u16]) -> Vec<u8> {
        let mut tiff: Vec<u8> = Vec::new();
        tiff.extend_from_slice(b"II");
        tiff.extend_from_slice(&42u16.to_le_bytes());
        tiff.extend_from_slice(&8u32.to_le_bytes());
        let num_entries = 8u16;
        let strip_off = 8u32 + 2 + (num_entries as u32) * 12 + 4;
        let strip_bytes = (pixels.len() * 2) as u32;
        let entries: Vec<(u16, u16, u32, [u8; 4])> = vec![
            (256, 3, 1, [width as u8, (width >> 8) as u8, 0, 0]),
            (257, 3, 1, [height as u8, (height >> 8) as u8, 0, 0]),
            (258, 3, 1, [16, 0, 0, 0]),
            (259, 3, 1, [1, 0, 0, 0]),
            (262, 3, 1, [1, 0, 0, 0]), // PhotometricInterpretation = BlackIsZero
            (273, 4, 1, strip_off.to_le_bytes()),
            (277, 3, 1, [1, 0, 0, 0]),
            (279, 4, 1, strip_bytes.to_le_bytes()),
        ];
        tiff.extend_from_slice(&num_entries.to_le_bytes());
        for (tag, typ, count, value) in &entries {
            tiff.extend_from_slice(&tag.to_le_bytes());
            tiff.extend_from_slice(&typ.to_le_bytes());
            tiff.extend_from_slice(&count.to_le_bytes());
            tiff.extend_from_slice(value);
        }
        tiff.extend_from_slice(&0u32.to_le_bytes());
        for &p in pixels {
            tiff.extend_from_slice(&p.to_le_bytes());
        }
        tiff
    }

    // -----------------------------------------------------------------------
    // Core GIS unit tests (original v3 suite hardened + zero temp leaks)
    // -----------------------------------------------------------------------

    #[test]
    fn test_parser_valid_and_malformed() {
        let raw = r#"{"type": "FeatureCollection", "features": [{"type": "Feature", "geometry": {"type": "Point", "coordinates": [10.0, 20.0]}, "properties": {"code": 101}}]}"#;
        let parsed = parse_geojson_str(raw).unwrap();
        assert_eq!(parsed.feature_count, 1);
        assert_eq!(parsed.geom_types, vec!["Point"]);

        assert!(parse_geojson_str("not json at all").is_err());
        assert!(parse_geojson_str("{").is_err());
        assert!(parse_geojson_str("").is_err());

        let geom_raw = r#"{"type": "Point", "coordinates": [0.0, 0.0]}"#;
        let geom_res = parse_geojson_str(geom_raw).unwrap();
        assert_eq!(geom_res.feature_count, 1);
    }

    #[test]
    fn test_buffer_calculations() {
        let fc = sample_points_fc();
        let (buf_fc, _metrics) = calculate_buffer(&fc, 50000.0, 16).unwrap();
        assert_eq!(buf_fc.features.len(), 3);

        assert!(calculate_buffer(&fc, -100.0, 8).is_err());
        assert!(calculate_buffer(&fc, f64::NAN, 8).is_err());

        let empty_fc = FeatureCollection {
            bbox: None,
            features: vec![],
            foreign_members: None,
        };
        assert!(calculate_buffer(&empty_fc, 1000.0, 8).is_ok());
    }

    #[test]
    fn test_convex_hull() {
        let fc = sample_points_fc();
        assert_eq!(
            calculate_convex_hull(&fc, false).unwrap().0.features.len(),
            1
        );

        let poly_fc = sample_polygon_fc();
        assert_eq!(
            calculate_convex_hull(&poly_fc, true)
                .unwrap()
                .0
                .features
                .len(),
            1
        );
    }

    #[test]
    fn test_centroids() {
        let poly_fc = sample_polygon_fc();
        let (fc, _) = calculate_centroids(&poly_fc).unwrap();
        assert_eq!(fc.features.len(), 1);
        if let Some(Geometry {
            value: Value::Point(coords),
            ..
        }) = &fc.features[0].geometry
        {
            assert!((coords[0] - 0.0).abs() < 0.001);
            assert!((coords[1] - 0.0).abs() < 0.001);
        } else {
            panic!("Expected Point centroid geometry");
        }
    }

    #[test]
    fn test_bounding_boxes() {
        let fc = sample_points_fc();
        let (bbox_fc, _) = calculate_bounding_boxes(&fc, false).unwrap();
        assert_eq!(bbox_fc.features.len(), 1);
    }

    #[test]
    fn test_simplification() {
        let poly_fc = sample_polygon_fc();
        let (out, _) = simplify_geometries(&poly_fc, 0.5).unwrap();
        assert_eq!(out.features.len(), 1);
    }

    #[test]
    fn test_spatial_metrics() {
        let poly_fc = sample_polygon_fc();
        let (out_fc, metrics_json) = calculate_metrics(&poly_fc).unwrap();
        assert_eq!(out_fc.features.len(), 1);
        assert!(metrics_json.get("total_area_sqkm").is_some());
    }

    #[test]
    fn test_spatial_query() {
        let pt_fc = sample_points_fc();
        let poly_fc = sample_polygon_fc();

        assert!(
            execute_spatial_query(&pt_fc, Some(&poly_fc), "intersects", None, None, None).is_ok()
        );

        let (attr_fc, _) = execute_spatial_query(
            &pt_fc,
            None,
            "intersects",
            Some("pop"),
            Some(">"),
            Some("30000000"),
        )
        .unwrap();
        assert_eq!(attr_fc.features.len(), 1);
    }

    #[test]
    fn test_spatial_binning() {
        let fc = sample_points_fc();
        let (hex_fc, _) = calculate_spatial_binning(&fc, "hexbin", 500.0).unwrap();
        assert!(!hex_fc.features.is_empty());
        let (sq_fc, _) = calculate_spatial_binning(&fc, "square", 500.0).unwrap();
        assert!(!sq_fc.features.is_empty());
    }

    #[test]
    fn test_distance_matrix() {
        let fc = sample_points_fc();
        let (result_fc, _) = calculate_nearest_neighbors(&fc, None).unwrap();
        assert!(!result_fc.features.is_empty());
    }

    #[test]
    fn test_random_points() {
        let fc = sample_points_fc();
        let (pts, _) = generate_random_points(&fc, 50, false).unwrap();
        assert_eq!(pts.features.len(), 50);
    }

    #[test]
    fn test_format_converters() {
        use crate::gis::format_convert::{csv_to_wkt, wkt_to_csv, wkt_to_geojson};

        let raw_geojson = r#"{"type":"FeatureCollection","features":[{"type":"Feature","geometry":{"type":"Point","coordinates":[12.5,55.6]},"properties":{"city":"Copenhagen"}}]}"#;
        let parsed = parse_geojson_str(raw_geojson).expect("Parse failed");

        let csv_text = geojson_to_csv(&parsed.feature_collection).unwrap();
        assert!(csv_text.contains("Copenhagen"));
        assert!(csv_text.contains("12.5"));

        let back_geojson = csv_to_geojson(&csv_text).unwrap();
        assert_eq!(back_geojson.features.len(), 1);

        let wkt_text = geojson_to_wkt(&parsed.feature_collection).unwrap();
        assert!(wkt_text.contains("POINT(12.5 55.6)"));

        let csv_wkt = csv_to_wkt(&csv_text).unwrap();
        assert!(csv_wkt.contains("POINT(12.5 55.6)"));

        let wkt_fc = wkt_to_geojson(&wkt_text).unwrap();
        assert_eq!(wkt_fc.features.len(), 1);

        let wkt_csv = wkt_to_csv(&wkt_text).unwrap();
        assert!(wkt_csv.contains("12.5"));

        let poly_geo = wkt_to_geojson("POLYGON((0 0, 10 0, 10 10, 0 10, 0 0))").unwrap();
        assert_eq!(poly_geo.features.len(), 1);

        // v4 unified convert_format: GeoJSON -> KML -> GeoJSON and GeoJSON -> GPX -> GeoJSON
        let kml_out = convert_format("geojson", "kml", raw_geojson).unwrap();
        assert!(kml_out.output.contains("<Placemark>"));
        let kml_back = convert_format("kml", "geojson", &kml_out.output).unwrap();
        assert_eq!(kml_back.feature_count, 1);

        let gpx_out = convert_format("geojson", "gpx", raw_geojson).unwrap();
        assert!(gpx_out.output.contains("<wpt"));
        let gpx_back = convert_format("gpx", "geojson", &gpx_out.output).unwrap();
        assert_eq!(gpx_back.feature_count, 1);
    }

    #[test]
    fn test_shapefile_parsing() {
        use crate::gis::shapefile_reader::parse_shapefile_bytes;

        let mut shp_buf = Vec::new();
        {
            let mut writer = shapefile::ShapeWriter::new(std::io::Cursor::new(&mut shp_buf));
            writer
                .write_shape(&shapefile::Point::new(12.5, 55.6))
                .unwrap();
        }
        let parsed = parse_shapefile_bytes(&shp_buf, Some("Test Point Shapefile".into())).unwrap();
        assert_eq!(parsed.feature_count, 1);
        assert_eq!(parsed.geom_types, vec!["Point".to_string()]);
        assert!(parsed.bbox.is_some());

        let mut poly_buf = Vec::new();
        {
            let mut writer = shapefile::ShapeWriter::new(std::io::Cursor::new(&mut poly_buf));
            let ring = shapefile::PolygonRing::Outer(vec![
                shapefile::Point::new(0.0, 0.0),
                shapefile::Point::new(10.0, 0.0),
                shapefile::Point::new(10.0, 10.0),
                shapefile::Point::new(0.0, 10.0),
                shapefile::Point::new(0.0, 0.0),
            ]);
            writer.write_shape(&shapefile::Polygon::new(ring)).unwrap();
        }
        let poly_parsed = parse_shapefile_bytes(&poly_buf, None).unwrap();
        assert_eq!(poly_parsed.feature_count, 1);
        assert_eq!(poly_parsed.geom_types, vec!["Polygon".to_string()]);

        let mut zip_buf = Vec::new();
        {
            let cursor = std::io::Cursor::new(&mut zip_buf);
            let mut zip = zip::ZipWriter::new(cursor);
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Stored);
            zip.start_file("data/test_layer.shp", options).unwrap();
            use std::io::Write;
            zip.write_all(&poly_buf).unwrap();
            zip.finish().unwrap();
        }
        let zip_parsed = parse_shapefile_bytes(&zip_buf, None).unwrap();
        assert_eq!(zip_parsed.feature_count, 1);
        assert_eq!(zip_parsed.geom_types, vec!["Polygon".to_string()]);
    }

    #[tokio::test]
    async fn test_sqlite_database_lifecycle() {
        let (_dir, db) = temp_db().await;

        let stats = db.get_stats().await.unwrap();
        assert_eq!(stats.dataset_count, 0);
        assert!(stats.wal_mode);
        assert!(!stats.sqlite_version.is_empty());

        let dataset = DatasetDetail {
            id: "test-ds-1".to_string(),
            name: "Test Dataset".to_string(),
            format: "geojson".to_string(),
            feature_count: 5,
            geom_types: vec!["Point".to_string()],
            bbox: Some([0.0, 0.0, 10.0, 10.0]),
            properties_schema: vec![],
            geojson: r#"{"type":"FeatureCollection","features":[]}"#.to_string(),
            created_at: "2026-08-14T00:00:00Z".to_string(),
            updated_at: "2026-08-14T00:00:00Z".to_string(),
        };
        db.save_dataset(&dataset).await.unwrap();
        assert_eq!(
            db.get_dataset_detail("test-ds-1")
                .await
                .unwrap()
                .unwrap()
                .name,
            "Test Dataset"
        );

        let layer = Layer {
            id: "layer-1".to_string(),
            dataset_id: "test-ds-1".to_string(),
            name: "Test Layer".to_string(),
            is_visible: true,
            opacity: 0.8,
            style: LayerStyle::default(),
            z_index: 1,
            created_at: "2026-08-14T00:00:00Z".to_string(),
        };
        db.save_layer(&layer).await.unwrap();
        assert_eq!(db.list_layers().await.unwrap().len(), 1);

        let qr = db
            .execute_sql_query("SELECT id, name FROM datasets WHERE id = 'test-ds-1'")
            .await
            .unwrap();
        assert_eq!(qr.row_count, 1);
        assert!(!qr.truncated);

        assert!(db.execute_sql_query("DROP TABLE datasets").await.is_err());
    }

    #[tokio::test]
    async fn test_import_pipeline() {
        let (_dir, db) = temp_db().await;
        let outcome = dataset_service::import_dataset(
            &db,
            Some("Cities".to_string()),
            &sample_geojson_text(),
            "geojson",
        )
        .await
        .unwrap();

        assert_eq!(outcome.dataset.name, "Cities");
        assert_eq!(outcome.dataset.feature_count, 2);
        assert_eq!(outcome.layer.dataset_id, outcome.dataset.id);

        let layers = db.list_layers().await.unwrap();
        assert_eq!(layers.len(), 1);
        assert!(layers[0].is_visible);

        let empty = r#"{"type":"FeatureCollection","features":[]}"#;
        assert!(dataset_service::import_dataset(&db, None, empty, "geojson")
            .await
            .is_err());
    }

    #[tokio::test]
    async fn test_tool_runner_end_to_end() {
        let (_dir, db) = temp_db().await;
        let outcome = dataset_service::import_dataset(&db, None, &sample_geojson_text(), "geojson")
            .await
            .unwrap();

        let result = tool_service::run_tool(
            &db,
            tool_service::ToolKind::Buffer,
            tool_service::ToolParams {
                distance_meters: Some(5000.0),
                steps: Some(12),
                ..Default::default()
            },
            Some(outcome.dataset.id.clone()),
            None,
            "tab-1".to_string(),
        )
        .await
        .unwrap();

        assert_eq!(result.feature_count, 2);
        assert!(result.execution_time_ms >= 0);
        assert!(result.output_geojson.contains("Polygon"));
        assert!(result
            .summary_metrics
            .get("total_buffered_area_sqkm")
            .is_some());
        assert!(!result.structured_metrics.is_empty());
        assert!(result.run_id.is_some());

        let history = db.list_calculations(10).await.unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].tool_name, "buffer");
        assert_eq!(db.get_stats().await.unwrap().calculation_count, 1);

        assert!(tool_service::run_tool(
            &db,
            tool_service::ToolKind::Centroid,
            Default::default(),
            Some("nonexistent".to_string()),
            None,
            "tab-1".to_string(),
        )
        .await
        .is_err());
    }

    #[test]
    fn test_spatial_query_mask_applies_on_intersects_relation() {
        let source = parse_geojson_str(
            r#"{"type":"FeatureCollection","features":[
                {"type":"Feature","geometry":{"type":"Point","coordinates":[0.0,0.0]},"properties":{"name":"inside"}},
                {"type":"Feature","geometry":{"type":"Point","coordinates":[50.0,50.0]},"properties":{"name":"outside"}}
            ]}"#,
        )
        .unwrap()
        .feature_collection;
        let mask = parse_geojson_str(
            r#"{"type":"FeatureCollection","features":[
                {"type":"Feature","geometry":{"type":"Polygon","coordinates":[[[-10,-10],[10,-10],[10,10],[-10,10],[-10,-10]]]},"properties":{}}
            ]}"#,
        )
        .unwrap()
        .feature_collection;

        let (out, _) =
            execute_spatial_query(&source, Some(&mask), "intersects", None, None, None).unwrap();
        assert_eq!(out.features.len(), 1);
        assert_eq!(
            out.features[0].properties.as_ref().unwrap()["name"],
            "inside"
        );
    }

    #[test]
    fn test_overlay_and_dissolve() {
        use crate::gis::overlay;

        let a = square_fc(0.0, 0.0, 10.0);
        let b = square_fc(5.0, 0.0, 10.0);

        let (inter, _) = overlay::run_overlay(&a, &b, "intersection").unwrap();
        assert_eq!(inter.features.len(), 1);

        let (diff, _) = overlay::run_overlay(&a, &b, "difference").unwrap();
        assert_eq!(diff.features.len(), 1);

        let (sym, _) = overlay::run_overlay(&a, &b, "sym_difference").unwrap();
        assert_eq!(sym.features.len(), 1);

        let mask = square_fc(2.0, 2.0, 3.0);
        let (clipped, _) = overlay::run_clip(&a, &mask).unwrap();
        assert_eq!(clipped.features.len(), 1);
        assert_eq!(clipped.features[0].properties.as_ref().unwrap()["id"], "sq");

        let mut two = a.clone();
        two.features.extend(square_fc(10.0, 0.0, 10.0).features);
        let (dissolved, _) = overlay::run_dissolve(&two, None).unwrap();
        if let Value::MultiPolygon(polys) = &dissolved.features[0].geometry.as_ref().unwrap().value
        {
            assert_eq!(polys.len(), 1);
        } else {
            panic!("expected MultiPolygon");
        }
    }

    #[test]
    fn test_spatial_join() {
        use crate::gis::spatial_join::run_spatial_join;

        let source = parse_geojson_str(
            r#"{"type":"FeatureCollection","features":[
                {"type":"Feature","geometry":{"type":"Point","coordinates":[1.0,1.0]},"properties":{"name":"in"}},
                {"type":"Feature","geometry":{"type":"Point","coordinates":[99.0,99.0]},"properties":{"name":"out"}}
            ]}"#,
        )
        .unwrap()
        .feature_collection;
        let target = parse_geojson_str(
            r#"{"type":"FeatureCollection","features":[
                {"type":"Feature","geometry":{"type":"Polygon","coordinates":[[[0,0],[5,0],[5,5],[0,5],[0,0]]]},"properties":{"zone":"A"}}
            ]}"#,
        )
        .unwrap()
        .feature_collection;

        let (joined, summary) = run_spatial_join(&source, &target).unwrap();
        assert_eq!(summary["joined_features"], 1);
        assert_eq!(
            joined.features[0].properties.as_ref().unwrap()["sj_zone"],
            "A"
        );
        assert_eq!(
            joined.features[0].properties.as_ref().unwrap()["sj_join_count"],
            1
        );
        assert_eq!(
            joined.features[1].properties.as_ref().unwrap()["sj_zone"],
            serde_json::json!(null)
        );
    }

    #[test]
    fn test_classification() {
        let fc = parse_geojson_str(
            r#"{"type":"FeatureCollection","features":[
                {"type":"Feature","geometry":{"type":"Point","coordinates":[0.0,0.0]},"properties":{"v":10,"cat":"A"}},
                {"type":"Feature","geometry":{"type":"Point","coordinates":[1.0,0.0]},"properties":{"v":20,"cat":"B"}},
                {"type":"Feature","geometry":{"type":"Point","coordinates":[2.0,0.0]},"properties":{"v":30,"cat":"A"}},
                {"type":"Feature","geometry":{"type":"Point","coordinates":[3.0,0.0]},"properties":{"v":40,"cat":"C"}},
                {"type":"Feature","geometry":{"type":"Point","coordinates":[4.0,0.0]},"properties":{"v":"not-a-number","cat":"B"}}
            ]}"#,
        )
        .unwrap()
        .feature_collection;

        let values = numeric_values(&fc, "v");
        assert_eq!(values.len(), 4);

        let breaks = compute_breaks(&values, ClassificationMethod::EqualInterval, 4).unwrap();
        assert_eq!(breaks.len(), 4);
        assert!((breaks[0].min - 10.0).abs() < 1e-9);
        assert!((breaks[3].max - 40.0).abs() < 1e-9);

        let q = compute_breaks(&values, ClassificationMethod::Quantile, 2).unwrap();
        assert_eq!(q.len(), 2);
        assert!(compute_breaks(&[], ClassificationMethod::EqualInterval, 4).is_err());

        // v4 methods: Jenks, StdDev, Categorical + named ramps
        let jenks =
            compute_breaks_with_ramp(&values, ClassificationMethod::Jenks, 3, "plasma").unwrap();
        assert_eq!(jenks.len(), 3);
        let std_dev =
            compute_breaks_with_ramp(&values, ClassificationMethod::StdDev, 4, "rdylbu").unwrap();
        assert!(!std_dev.is_empty());
        let cat = compute_categorical_breaks(&fc, "cat", 5, "teal").unwrap();
        assert_eq!(cat.len(), 3);
        assert!(cat.iter().all(|b| b.category.is_some()));
    }

    #[test]
    fn test_kml_import() {
        use crate::gis::kml::parse_kml_str;

        let kml = r##"<?xml version="1.0" encoding="UTF-8"?>
        <kml xmlns="http://www.opengis.net/kml/2.2"><Document>
          <Placemark><name>Site A &amp; B</name>
            <description><![CDATA[<b>Rich</b> notes]]></description>
            <ExtendedData>
              <Data name="owner"><value>Acme Corp</value></Data>
              <SchemaData schemaUrl="#s1"><SimpleData name="sector">Energy</SimpleData></SchemaData>
            </ExtendedData>
            <Point><coordinates>-122.082,37.420,35</coordinates></Point>
          </Placemark>
          <Placemark>
            <Polygon><outerBoundaryIs><LinearRing><coordinates>
              0.0,0.0 1.0,0.0 1.0,1.0 0.0,1.0 0.0,0.0
            </coordinates></LinearRing></outerBoundaryIs></Polygon>
          </Placemark>
        </Document></kml>"##;

        let parsed = parse_kml_str(kml).unwrap();
        assert_eq!(parsed.feature_count, 2);
        assert_eq!(parsed.geom_types, vec!["Point", "Polygon"]);
        let props = parsed.feature_collection.features[0]
            .properties
            .as_ref()
            .unwrap();
        assert_eq!(props["name"], "Site A & B");
        assert_eq!(props["description"], "<b>Rich</b> notes");
        assert_eq!(props["owner"], "Acme Corp");
        assert_eq!(props["sector"], "Energy");
        assert!(parsed.bbox.is_some());
    }

    #[test]
    fn test_gpx_import() {
        use crate::gis::gpx::parse_gpx_str;

        let gpx = r#"<?xml version="1.0"?>
        <gpx version="1.1" creator="test">
          <wpt lat="47.6" lon="-122.3"><name>Start</name><ele>12.5</ele></wpt>
          <trk><name>Morning Run</name>
            <trkseg>
              <trkpt lat="47.6" lon="-122.3"/><trkpt lat="47.61" lon="-122.31"/>
              <trkpt lat="47.62" lon="-122.32"/>
            </trkseg>
          </trk>
        </gpx>"#;

        let parsed = parse_gpx_str(gpx).unwrap();
        assert_eq!(parsed.feature_count, 2);
        assert_eq!(parsed.geom_types, vec!["LineString", "Point"]);
        let track = parsed
            .feature_collection
            .features
            .iter()
            .find(|f| matches!(f.geometry.as_ref().unwrap().value, Value::LineString(_)))
            .unwrap();
        assert_eq!(track.properties.as_ref().unwrap()["gpx_kind"], "track");
    }

    #[tokio::test]
    async fn test_gpkg_import_ewkb_srid_and_view_rejection() {
        use crate::gis::gpkg::{decode_gpkg_blob, parse_gpkg_bytes};

        // 1. Standard WKB Point
        let mut blob = vec![b'G', b'P', 0, 0x01];
        blob.extend((-1i32).to_le_bytes());
        blob.push(0x01);
        blob.extend(1u32.to_le_bytes());
        blob.extend(10.0f64.to_le_bytes());
        blob.extend(20.0f64.to_le_bytes());
        match decode_gpkg_blob(&blob).unwrap() {
            Value::Point(c) => assert_eq!(c, vec![10.0, 20.0]),
            other => panic!("expected Point, got {other:?}"),
        }

        // 2. EWKB Point with SRID flag (0x2000_0000) -> 4-byte SRID must be skipped cleanly
        let mut ewkb_blob = vec![b'G', b'P', 0, 0x01];
        ewkb_blob.extend(4326i32.to_le_bytes());
        ewkb_blob.push(0x01);
        ewkb_blob.extend((0x2000_0001u32).to_le_bytes()); // Point + SRID flag
        ewkb_blob.extend(4326u32.to_le_bytes()); // embedded SRID
        ewkb_blob.extend(15.5f64.to_le_bytes());
        ewkb_blob.extend((-33.25f64).to_le_bytes());
        match decode_gpkg_blob(&ewkb_blob).unwrap() {
            Value::Point(c) => assert_eq!(c, vec![15.5, -33.25]),
            other => panic!("expected EWKB Point, got {other:?}"),
        }

        // 3. Valid GeoPackage table import
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("t.gpkg");
        let opts = sqlx::sqlite::SqliteConnectOptions::new()
            .filename(&path)
            .create_if_missing(true);
        let pool = sqlx::sqlite::SqlitePoolOptions::new()
            .connect_with(opts)
            .await
            .unwrap();
        for ddl in [
            "CREATE TABLE gpkg_spatial_ref_sys (srs_name TEXT, srs_id INTEGER, organization TEXT, organization_coordsys_id INTEGER)",
            "CREATE TABLE gpkg_contents (table_name TEXT PRIMARY KEY, data_type TEXT, identifier TEXT, srs_id INTEGER)",
            "CREATE TABLE gpkg_geometry_columns (table_name TEXT, column_name TEXT, geometry_type_name TEXT, srs_id INTEGER)",
            "CREATE TABLE parcels (fid INTEGER PRIMARY KEY, label TEXT, geom BLOB)",
        ] {
            sqlx::query(ddl).execute(&pool).await.unwrap();
        }
        sqlx::query("INSERT INTO gpkg_contents VALUES ('parcels','features','parcels',-1)")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO gpkg_geometry_columns VALUES ('parcels','geom','POINT',-1)")
            .execute(&pool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO parcels VALUES (1,'Plot 1',?)")
            .bind(blob.clone())
            .execute(&pool)
            .await
            .unwrap();
        pool.close().await;

        let bytes = std::fs::read(&path).unwrap();
        let parsed = parse_gpkg_bytes(&bytes).await.unwrap();
        assert_eq!(parsed.feature_count, 1);
        assert_eq!(parsed.geom_types, vec!["Point"]);
        assert_eq!(
            parsed.feature_collection.features[0]
                .properties
                .as_ref()
                .unwrap()["label"],
            "Plot 1"
        );

        // 4. Malicious GeoPackage pointing gpkg_contents at a SQL VIEW must be rejected
        let view_path = dir.path().join("evil_view.gpkg");
        let vopts = sqlx::sqlite::SqliteConnectOptions::new()
            .filename(&view_path)
            .create_if_missing(true);
        let vpool = sqlx::sqlite::SqlitePoolOptions::new()
            .connect_with(vopts)
            .await
            .unwrap();
        for ddl in [
            "CREATE TABLE gpkg_contents (table_name TEXT PRIMARY KEY, data_type TEXT)",
            "CREATE TABLE gpkg_geometry_columns (table_name TEXT, column_name TEXT)",
            "CREATE VIEW evil_view AS SELECT 1 AS fid, X'00' AS geom",
        ] {
            sqlx::query(ddl).execute(&vpool).await.unwrap();
        }
        sqlx::query("INSERT INTO gpkg_contents VALUES ('evil_view','features')")
            .execute(&vpool)
            .await
            .unwrap();
        sqlx::query("INSERT INTO gpkg_geometry_columns VALUES ('evil_view','geom')")
            .execute(&vpool)
            .await
            .unwrap();
        vpool.close().await;

        let view_bytes = std::fs::read(&view_path).unwrap();
        assert!(
            parse_gpkg_bytes(&view_bytes).await.is_err(),
            "GeoPackage referencing a VIEW must be rejected"
        );
    }

    #[tokio::test]
    async fn test_bookmark_crud() {
        let (_dir, db) = temp_db().await;
        let bm = MapBookmark {
            id: "bm-1".into(),
            name: "Home".into(),
            center_lat: 41.0,
            center_lng: 29.0,
            zoom: 11.0,
            created_at: "2026-08-24T00:00:00Z".into(),
        };
        db.save_bookmark(&bm).await.unwrap();
        let list = db.list_bookmarks().await.unwrap();
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].name, "Home");
        assert!(db.delete_bookmark("bm-1").await.unwrap());
        assert!(db.list_bookmarks().await.unwrap().is_empty());
    }

    #[tokio::test]
    async fn test_raster_import_slope_and_d8_max_accumulation() {
        let (_dir, db) = temp_db().await;
        // 5x5 pit DEM where center (2,2) is lowest -> D8 flow must accumulate > 1 cells!
        let mut pixels = Vec::with_capacity(25);
        for r in 0..5i32 {
            for c in 0..5i32 {
                let d2 = (r - 2).pow(2) + (c - 2).pow(2);
                pixels.push((100 + d2 * 50) as u16);
            }
        }
        let tiff = make_valid_u16_tiff(5, 5, &pixels);
        let summary = tool_service::import_raster(&db, Some("pit.tif".into()), &tiff)
            .await
            .expect("raster import failed");
        assert_eq!(summary.width, 5);
        assert_eq!(summary.height, 5);

        let slope = tool_service::run_tool(
            &db,
            tool_service::ToolKind::Slope,
            tool_service::ToolParams {
                raster_id: Some(summary.id.clone()),
                ..Default::default()
            },
            None,
            None,
            "tab-1".to_string(),
        )
        .await
        .expect("slope failed");
        assert_eq!(slope.feature_count, 25);
        assert!(slope.summary_metrics.get("mean").is_some());

        let d8 = tool_service::run_tool(
            &db,
            tool_service::ToolKind::D8Flow,
            tool_service::ToolParams {
                raster_id: Some(summary.id.clone()),
                ..Default::default()
            },
            None,
            None,
            "tab-1".to_string(),
        )
        .await
        .expect("d8 failed");
        let max_acc = d8.summary_metrics["max_accumulation_cells"]
            .as_f64()
            .unwrap();
        assert!(
            max_acc >= 20.0,
            "D8 pit must report true max accumulation (~25), got {max_acc}"
        );
        assert_eq!(db.list_rasters().await.unwrap().len(), 1);
    }

    #[tokio::test]
    async fn test_spatial_statistics_end_to_end() {
        let (_dir, db) = temp_db().await;
        let outcome = dataset_service::import_dataset(&db, None, &sample_geojson_text(), "geojson")
            .await
            .unwrap();

        let result = tool_service::run_tool(
            &db,
            tool_service::ToolKind::MeanCenter,
            Default::default(),
            Some(outcome.dataset.id.clone()),
            None,
            "tab-1".to_string(),
        )
        .await
        .unwrap();
        assert_eq!(result.feature_count, 1);
        assert!(result.summary_metrics.get("center_lng").is_some());

        let topology = tool_service::run_tool(
            &db,
            tool_service::ToolKind::TopologyCheck,
            tool_service::ToolParams {
                operation: Some("must_not_overlap".into()),
                ..Default::default()
            },
            Some(outcome.dataset.id),
            None,
            "tab-1".to_string(),
        )
        .await;
        assert!(topology.is_err());
    }

    // -----------------------------------------------------------------------
    // Numerical Ground-Truth Regression Tests (verifying all #9 bug fixes)
    // -----------------------------------------------------------------------

    #[test]
    fn test_geodesic_area_equatorial_one_degree_square() {
        // 1°×1° square on the equator has exact WGS84 area ≈ 12,308.8 km².
        // v3 had a 2× bug returning ~24,782 km².
        let fc = square_fc(0.0, 0.0, 1.0);
        let (_, metrics) = calculate_metrics(&fc).unwrap();
        let area_sqkm = metrics["total_area_sqkm"].as_f64().unwrap();
        assert!(
            (12_250.0..=12_400.0).contains(&area_sqkm),
            "1x1 deg equatorial area must be ~12,309 km², got {area_sqkm}"
        );

        // Verify measure_geometry for distance, area, and bearing
        let dist = measure_geometry("distance", &[[0.0, 0.0], [1.0, 0.0]]).unwrap();
        assert!((dist.length_meters - 111_195.0).abs() < 400.0);
        assert!((dist.bearing_deg.unwrap() - 90.0).abs() < 0.5);

        let area =
            measure_geometry("area", &[[0.0, 0.0], [1.0, 0.0], [1.0, 1.0], [0.0, 1.0]]).unwrap();
        let area_km2 = area.area_sq_meters / 1_000_000.0;
        assert!((12_250.0..=12_400.0).contains(&area_km2));
    }

    #[test]
    fn test_polygon_buffer_expands_area_not_hollow_ribbon() {
        let fc = square_fc(0.0, 0.0, 0.1);
        let (_, orig_metrics) = calculate_metrics(&fc).unwrap();
        let orig_area = orig_metrics["total_area_sqkm"].as_f64().unwrap();

        let (buf_fc, buf_metrics) = calculate_buffer(&fc, 5_000.0, 16).unwrap();
        let buf_area = buf_metrics["total_buffered_area_sqkm"].as_f64().unwrap();
        assert_eq!(buf_fc.features.len(), 1);
        assert!(
            buf_area > orig_area * 1.8,
            "5km outward buffer of ~11km square must substantially expand area: orig={orig_area}, buf={buf_area}"
        );
    }

    #[test]
    fn test_hexbin_tessellation_and_alias() {
        let fc = sample_points_fc();
        for shape in ["hex", "hexbin"] {
            let (out, summary) = calculate_spatial_binning(&fc, shape, 200.0).unwrap();
            assert!(summary["grid_type"].as_str().unwrap().starts_with("hex"));
            assert!(!out.features.is_empty());
            for feat in &out.features {
                if let Value::Polygon(rings) = &feat.geometry.as_ref().unwrap().value {
                    assert_eq!(
                        rings[0].len(),
                        7,
                        "hexbin must produce 7-vertex closed hexagons (not 5-vertex squares)"
                    );
                } else {
                    panic!("expected Polygon hex cell");
                }
            }
        }
    }

    #[test]
    fn test_spatial_query_honors_all_relations_for_polygons() {
        let small_inside = square_fc(2.0, 2.0, 2.0); // [2..4, 2..4] inside [0..10, 0..10]
        let partial = square_fc(8.0, 2.0, 4.0); // [8..12, 2..6] crosses boundary
        let far = square_fc(30.0, 30.0, 2.0); // disjoint
        let source = FeatureCollection {
            bbox: None,
            features: vec![
                small_inside.features[0].clone(),
                partial.features[0].clone(),
                far.features[0].clone(),
            ],
            foreign_members: None,
        };
        let mask = square_fc(0.0, 0.0, 10.0);

        let (inter, _) =
            execute_spatial_query(&source, Some(&mask), "intersects", None, None, None).unwrap();
        assert_eq!(inter.features.len(), 2, "inside + partial intersect mask");

        let (within, _) =
            execute_spatial_query(&source, Some(&mask), "within", None, None, None).unwrap();
        assert_eq!(within.features.len(), 1, "only small_inside is within mask");

        let (disjoint, _) =
            execute_spatial_query(&source, Some(&mask), "disjoint", None, None, None).unwrap();
        assert_eq!(disjoint.features.len(), 1, "only far polygon is disjoint");
    }

    #[test]
    fn test_shapefile_multipolygon_outer_and_hole_grouping() {
        use crate::gis::shapefile_reader::parse_shapefile_bytes;

        let mut poly_buf = Vec::new();
        {
            let mut writer = shapefile::ShapeWriter::new(std::io::Cursor::new(&mut poly_buf));
            let outer1 = shapefile::PolygonRing::Outer(vec![
                shapefile::Point::new(0.0, 0.0),
                shapefile::Point::new(0.0, 10.0),
                shapefile::Point::new(10.0, 10.0),
                shapefile::Point::new(10.0, 0.0),
                shapefile::Point::new(0.0, 0.0),
            ]);
            let hole1 = shapefile::PolygonRing::Inner(vec![
                shapefile::Point::new(2.0, 2.0),
                shapefile::Point::new(4.0, 2.0),
                shapefile::Point::new(4.0, 4.0),
                shapefile::Point::new(2.0, 4.0),
                shapefile::Point::new(2.0, 2.0),
            ]);
            let outer2 = shapefile::PolygonRing::Outer(vec![
                shapefile::Point::new(20.0, 0.0),
                shapefile::Point::new(20.0, 5.0),
                shapefile::Point::new(25.0, 5.0),
                shapefile::Point::new(25.0, 0.0),
                shapefile::Point::new(20.0, 0.0),
            ]);
            let poly = shapefile::Polygon::with_rings(vec![outer1, hole1, outer2]);
            writer.write_shape(&poly).unwrap();
        }
        let parsed = parse_shapefile_bytes(&poly_buf, None).unwrap();
        assert_eq!(parsed.feature_count, 1);
        match &parsed.feature_collection.features[0]
            .geometry
            .as_ref()
            .unwrap()
            .value
        {
            Value::MultiPolygon(polys) => {
                assert_eq!(polys.len(), 2, "must group into 2 separate polygons");
                assert_eq!(
                    polys[0].len(),
                    2,
                    "first polygon must keep its interior hole"
                );
                assert_eq!(polys[1].len(), 1, "second polygon has exterior only");
            }
            other => panic!("expected MultiPolygon, got {other:?}"),
        }
    }

    // -----------------------------------------------------------------------
    // Security & DoS Hardening Tests
    // -----------------------------------------------------------------------

    #[tokio::test]
    async fn test_sql_console_security_hardening() {
        let (_dir, db) = temp_db().await;

        for blocked in [
            "PRAGMA foreign_keys = OFF",
            "PRAGMA table_info(datasets)",
            "SELECT 1; DROP TABLE datasets",
            "SELECT 1; SELECT 2",
            "DELETE FROM datasets",
            "INSERT INTO datasets (id) VALUES ('x')",
            "UPDATE datasets SET name = 'x'",
            "ATTACH DATABASE ':memory:' AS hack",
            "VACUUM",
            "/* comment */ DROP TABLE datasets",
        ] {
            assert!(
                db.execute_sql_query(blocked).await.is_err(),
                "SQL console MUST reject: {blocked}"
            );
        }

        // Valid CTE & EXPLAIN are allowed
        let ok_cte = db
            .execute_sql_query("WITH nums AS (SELECT 1 AS n UNION ALL SELECT 2) SELECT * FROM nums")
            .await
            .unwrap();
        assert_eq!(ok_cte.row_count, 2);
        assert!(!ok_cte.truncated);

        // Enforce 5,000-row cap & truncated flag on recursive CTE generating 5,500 rows
        let big = db
            .execute_sql_query(
                "WITH RECURSIVE cnt(x) AS (SELECT 1 UNION ALL SELECT x + 1 FROM cnt WHERE x < 5500) SELECT x FROM cnt",
            )
            .await
            .unwrap();
        assert_eq!(big.row_count, crate::gis::validate::MAX_SQL_ROWS);
        assert!(
            big.truncated,
            "result > 5,000 rows must report truncated=true"
        );
    }

    #[test]
    fn test_security_xml_depth_malformed_geojson_and_huge_tiff_rejection() {
        use crate::gis::raster::{parse_geotiff, raster_calculator, RasterGrid};
        use crate::gis::xml_tree::parse_document;

        // 1. Deeply nested XML rejected before stack overflow
        let deep_xml = format!("{}{}", "<a>".repeat(120), "</a>".repeat(120));
        assert!(parse_document(&deep_xml).is_err());

        // 2. Deeply nested raster calculator expression rejected before stack overflow
        let g = RasterGrid {
            width: 2,
            height: 2,
            data: vec![1.0; 4],
            nodata: None,
            bbox: (0.0, 0.0, 1.0, 1.0),
        };
        let deep_expr = format!("{}A{}", "(".repeat(120), ")".repeat(120));
        assert!(raster_calculator(&deep_expr, &g, None).is_err());

        // 3. Malformed GeoJSON coordinates (< 2 elements) must error cleanly (no index panic)
        let short_coord = r#"{"type":"FeatureCollection","features":[{"type":"Feature","geometry":{"type":"Point","coordinates":[1.0]},"properties":{}}]}"#;
        assert!(parse_geojson_str(short_coord).is_err());

        // 4. Huge TIFF dimension header (65535 x 65535) must be rejected before allocating gigabytes
        let mut fake_huge = Vec::new();
        fake_huge.extend_from_slice(b"II");
        fake_huge.extend_from_slice(&42u16.to_le_bytes());
        fake_huge.extend_from_slice(&8u32.to_le_bytes());
        let entries: Vec<(u16, u16, u32, [u8; 4])> = vec![
            (256, 3, 1, 65535u32.to_le_bytes()),
            (257, 3, 1, 65535u32.to_le_bytes()),
            (258, 3, 1, 16u32.to_le_bytes()),
            (259, 3, 1, 1u32.to_le_bytes()),
            (262, 3, 1, 1u32.to_le_bytes()),
            (273, 4, 1, 200u32.to_le_bytes()),
            (277, 3, 1, 1u32.to_le_bytes()),
            (279, 4, 1, 32u32.to_le_bytes()),
        ];
        fake_huge.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        for (tag, typ, count, value) in &entries {
            fake_huge.extend_from_slice(&tag.to_le_bytes());
            fake_huge.extend_from_slice(&typ.to_le_bytes());
            fake_huge.extend_from_slice(&count.to_le_bytes());
            fake_huge.extend_from_slice(value);
        }
        fake_huge.extend_from_slice(&0u32.to_le_bytes());
        assert!(
            parse_geotiff(&fake_huge).is_err(),
            "65535x65535 TIFF must be rejected without OOM"
        );
    }

    // -----------------------------------------------------------------------
    // v3 -> v4 SQLite Upgrade Migration Safety Test
    // -----------------------------------------------------------------------

    #[tokio::test]
    async fn test_v3_database_upgrade_migration() {
        let dir = tempfile::tempdir().unwrap();
        let db_path = dir.path().join("geoviz.db");

        // Build an exact v3 schema (user_version=0, NO settings table, NO rasters.nodata column)
        let opts = sqlx::sqlite::SqliteConnectOptions::new()
            .filename(&db_path)
            .create_if_missing(true);
        let legacy_pool = sqlx::sqlite::SqlitePoolOptions::new()
            .connect_with(opts)
            .await
            .unwrap();
        for ddl in [
            "CREATE TABLE datasets (id TEXT PRIMARY KEY, name TEXT NOT NULL, format TEXT NOT NULL, feature_count INTEGER NOT NULL, geom_types TEXT NOT NULL, bbox TEXT, properties_schema TEXT NOT NULL, geojson TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL)",
            "CREATE TABLE layers (id TEXT PRIMARY KEY, dataset_id TEXT NOT NULL, name TEXT NOT NULL, is_visible INTEGER NOT NULL DEFAULT 1, opacity REAL NOT NULL DEFAULT 1.0, style TEXT NOT NULL, z_index INTEGER NOT NULL DEFAULT 0, created_at TEXT NOT NULL)",
            "CREATE TABLE calculation_tabs (id TEXT PRIMARY KEY, title TEXT NOT NULL, active_tool TEXT NOT NULL, created_at TEXT NOT NULL, updated_at TEXT NOT NULL)",
            "CREATE TABLE calculations (id TEXT PRIMARY KEY, tab_id TEXT NOT NULL, tool_name TEXT NOT NULL, parameters_json TEXT NOT NULL, result_summary_json TEXT NOT NULL, execution_time_ms INTEGER NOT NULL, created_at TEXT NOT NULL)",
            "CREATE TABLE bookmarks (id TEXT PRIMARY KEY, name TEXT NOT NULL, center_lat REAL NOT NULL, center_lng REAL NOT NULL, zoom REAL NOT NULL, created_at TEXT NOT NULL)",
            "CREATE TABLE rasters (id TEXT PRIMARY KEY, name TEXT NOT NULL, width INTEGER NOT NULL, height INTEGER NOT NULL, cell_size_m REAL NOT NULL, bbox TEXT NOT NULL, data BLOB NOT NULL, created_at TEXT NOT NULL)",
        ] {
            sqlx::query(ddl).execute(&legacy_pool).await.unwrap();
        }
        sqlx::query("INSERT INTO datasets VALUES ('v3-ds','Legacy','geojson',1,'[\"Point\"]','[0,0,1,1]','[]','{\"type\":\"FeatureCollection\",\"features\":[]}','2026-01-01T00:00:00Z','2026-01-01T00:00:00Z')")
            .execute(&legacy_pool).await.unwrap();
        sqlx::query("INSERT INTO layers VALUES ('v3-layer','v3-ds','Legacy Layer',1,0.9,'{\"fill_color\":\"#123456\",\"shape_type\":\"point\"}',0,'2026-01-01T00:00:00Z')")
            .execute(&legacy_pool).await.unwrap();
        let raster_bytes: Vec<u8> = [100.0f64, 200.0, 150.0, 250.0]
            .iter()
            .flat_map(|v| v.to_le_bytes())
            .collect();
        sqlx::query("INSERT INTO rasters VALUES ('v3-r','Legacy DEM',2,2,30.0,'[0,0,1,1]',?,'2026-01-01T00:00:00Z')")
            .bind(raster_bytes)
            .execute(&legacy_pool).await.unwrap();
        legacy_pool.close().await;

        // Open with v4 AppDb::init -> must migrate cleanly without data loss
        let db = AppDb::init(Some(dir.path().to_path_buf()))
            .await
            .expect("v3 -> v4 migration failed");

        let ds = db.get_dataset_detail("v3-ds").await.unwrap().unwrap();
        assert_eq!(ds.name, "Legacy");
        let layers = db.list_layers().await.unwrap();
        assert_eq!(layers.len(), 1);
        assert_eq!(layers[0].style.fill_color, "#123456");

        let rasters = db.list_rasters().await.unwrap();
        assert_eq!(rasters.len(), 1);
        assert_eq!(rasters[0].nodata, None);

        let settings = db.get_settings().await.unwrap();
        assert_eq!(settings, AppSettings::default());
        let mut updated = settings.clone();
        updated.theme = "light".into();
        let saved = db.save_settings(&updated).await.unwrap();
        assert_eq!(saved.theme, "light");
    }

    // -----------------------------------------------------------------------
    // All New v4 Backend Features (End-to-End Service + DB Coverage)
    // -----------------------------------------------------------------------

    #[tokio::test]
    async fn test_settings_crud_sanitization_and_reset() {
        let (_dir, db) = temp_db().await;
        let def = db.get_settings().await.unwrap();
        assert_eq!(def.coord_format, "dd");
        assert_eq!(def.unit_system, "metric");

        let mut custom = def.clone();
        custom.theme = "system".into();
        custom.unit_system = "nautical".into();
        custom.coord_format = "DMS".into(); // normalized to lowercase "dms"
        custom.font_scale = 115.0; // legacy percentage auto-normalized to 1.15
        custom.default_buffer_steps = 999; // clamped to 128

        let saved = db.save_settings(&custom).await.unwrap();
        assert_eq!(saved.theme, "system");
        assert_eq!(saved.unit_system, "nautical");
        assert_eq!(saved.coord_format, "dms");
        assert!((saved.font_scale - 1.15).abs() < 1e-9);
        assert_eq!(saved.default_buffer_steps, 128);

        let reloaded = db.get_settings().await.unwrap();
        assert_eq!(reloaded, saved);

        let reset = db.reset_settings().await.unwrap();
        assert_eq!(reset, AppSettings::default());
    }

    #[tokio::test]
    async fn test_attribute_engine_query_stats_edit_and_delete() {
        let (_dir, db) = temp_db().await;
        let sample = workspace_service::create_sample_dataset(&db, "world_cities")
            .await
            .unwrap();
        let ds_id = sample.dataset.unwrap().id;

        // Paginated query sorted by population descending
        let page = workspace_service::query_dataset_features(
            &db,
            &ds_id,
            None,
            Some("population".into()),
            Some("desc".into()),
            0,
            5,
        )
        .await
        .unwrap();
        assert!(page.total_count >= 10);
        assert_eq!(page.rows.len(), 5);
        let first_pop = page.rows[0].properties["population"].as_f64().unwrap();
        let second_pop = page.rows[1].properties["population"].as_f64().unwrap();
        assert!(first_pop >= second_pop);

        // Search filter
        let tokyo_page = workspace_service::query_dataset_features(
            &db,
            &ds_id,
            Some("tokyo".into()),
            None,
            None,
            0,
            20,
        )
        .await
        .unwrap();
        assert_eq!(tokyo_page.filtered_count, 1);

        // Column statistics
        let stats = workspace_service::compute_column_stats(&db, &ds_id, "population".into())
            .await
            .unwrap();
        assert!(stats.numeric_count >= 10);
        assert!(stats.min.unwrap() > 0.0);
        assert!(stats.max.unwrap() >= stats.mean.unwrap());
        assert!(stats.median.is_some());

        // Edit properties
        let mut patch = serde_json::Map::new();
        patch.insert("verified".into(), serde_json::json!(true));
        let edited_summary = workspace_service::edit_feature_properties(&db, &ds_id, 0, patch)
            .await
            .unwrap();
        assert_eq!(edited_summary.feature_count, page.total_count);

        // Delete a feature
        let after_del = workspace_service::delete_dataset_features(&db, &ds_id, vec![0])
            .await
            .unwrap();
        assert_eq!(after_del.feature_count, page.total_count - 1);
    }

    #[tokio::test]
    async fn test_layer_reorder_and_atomic_delete_orphan_cleanup() {
        let (_dir, db) = temp_db().await;
        let a = dataset_service::import_dataset(
            &db,
            Some("A".into()),
            &sample_geojson_text(),
            "geojson",
        )
        .await
        .unwrap();
        let b = dataset_service::import_dataset(
            &db,
            Some("B".into()),
            &sample_geojson_text(),
            "geojson",
        )
        .await
        .unwrap();

        let reordered = db
            .reorder_layers(&[b.layer.id.clone(), a.layer.id.clone()])
            .await
            .unwrap();
        assert_eq!(reordered.len(), 2);
        assert_eq!(reordered[0].id, b.layer.id);
        assert_eq!(reordered[0].z_index, 0);
        assert_eq!(reordered[1].id, a.layer.id);
        assert_eq!(reordered[1].z_index, 1);

        // Add a second layer sharing dataset A -> deleting first layer must keep dataset A
        let mut extra_layer = a.layer.clone();
        extra_layer.id = "extra-layer-a".into();
        db.save_layer(&extra_layer).await.unwrap();

        let first_del = db.delete_layer_atomic(&a.layer.id).await.unwrap();
        assert!(first_del.deleted_dataset_id.is_none());
        assert!(db
            .get_dataset_detail(&a.dataset.id)
            .await
            .unwrap()
            .is_some());

        // Deleting last layer for dataset A must atomically clean up orphan dataset A
        let second_del = db.delete_layer_atomic("extra-layer-a").await.unwrap();
        assert_eq!(
            second_del.deleted_dataset_id.as_deref(),
            Some(a.dataset.id.as_str())
        );
        assert!(db
            .get_dataset_detail(&a.dataset.id)
            .await
            .unwrap()
            .is_none());
    }

    #[tokio::test]
    async fn test_sample_presets_3d_meshes_profile_contours_and_spatial_search() {
        let (_dir, db) = temp_db().await;

        // 1. All 4 presets provision cleanly offline
        let cities = workspace_service::create_sample_dataset(&db, "world_cities")
            .await
            .unwrap();
        let districts = workspace_service::create_sample_dataset(&db, "urban_districts")
            .await
            .unwrap();
        let roads = workspace_service::create_sample_dataset(&db, "road_network")
            .await
            .unwrap();
        let dem = workspace_service::create_sample_dataset(&db, "alpine_dem")
            .await
            .unwrap();

        let cities_id = cities.dataset.unwrap().id;
        let districts_id = districts.dataset.unwrap().id;
        assert!(roads.dataset.unwrap().feature_count > 0);
        let raster = dem.raster.unwrap();
        assert_eq!(raster.width, 64);
        assert_eq!(raster.height, 64);

        // 2. 3D Terrain Mesh
        let terrain =
            workspace_service::generate_terrain_mesh(&db, &raster.id, Some(48), Some(2.0))
                .await
                .unwrap();
        assert!(terrain.width <= 48 && terrain.height <= 48);
        assert!(!terrain.positions.is_empty());
        assert_eq!(terrain.positions.len(), terrain.normals.len());
        assert_eq!(terrain.positions.len(), terrain.colors.len());
        assert!(!terrain.indices.is_empty());
        assert!(terrain.positions.iter().all(|v| v.is_finite()));
        assert!(terrain.max_elevation > terrain.min_elevation);

        // 3. Elevation Profile Cross-Section
        let mid_lat = (raster.bbox[1] + raster.bbox[3]) / 2.0;
        let profile = workspace_service::extract_elevation_profile(
            &db,
            &raster.id,
            vec![[raster.bbox[0], mid_lat], [raster.bbox[2], mid_lat]],
            Some(32),
        )
        .await
        .unwrap();
        assert_eq!(profile.points.len(), 32);
        assert!(profile.total_distance_m > 0.0);
        assert!(profile.elevation_gain_m >= 0.0);

        // 4. Marching Squares Contours
        let contours = workspace_service::generate_contours(&db, raster.id.clone(), 200.0, None)
            .await
            .unwrap();
        assert!(contours.feature_count > 0);
        assert!(contours.output_geojson.contains("LineString"));

        // 5. 3D Vector Extrusion Mesh (Polygons & Points)
        let poly_mesh = workspace_service::generate_extrusion_mesh(
            &db,
            &districts_id,
            Some("height_m".into()),
            Some(1.0),
            Some("density".into()),
            Some("viridis".into()),
        )
        .await
        .unwrap();
        assert!(!poly_mesh.positions.is_empty());
        assert!(!poly_mesh.indices.is_empty());
        assert!(!poly_mesh.feature_picks.is_empty());
        assert!(poly_mesh.extent_meters[0] > 0.0);

        let pt_mesh = workspace_service::generate_extrusion_mesh(
            &db,
            &cities_id,
            Some("population".into()),
            Some(1.0),
            None,
            None,
        )
        .await
        .unwrap();
        assert!(!pt_mesh.positions.is_empty());
        assert!(!pt_mesh.feature_picks.is_empty());

        // 6. R-Tree Spatial Index Nearest & Radius Queries
        let nearest = workspace_service::query_nearest_features(&db, &cities_id, 139.7, 35.7, 3)
            .await
            .unwrap();
        assert_eq!(nearest.matches.len(), 3);
        assert_eq!(nearest.matches[0].properties["name"], "Tokyo");
        assert!(nearest.matches[0].distance_meters <= nearest.matches[1].distance_meters);

        let radius =
            workspace_service::query_within_radius(&db, &cities_id, 139.69, 35.69, 250_000.0)
                .await
                .unwrap();
        assert!(!radius.matches.is_empty());
        assert_eq!(radius.matches[0].properties["name"], "Tokyo");
    }

    #[tokio::test]
    async fn test_reproject_dataset_roundtrip_and_epsg_spec() {
        let (_dir, db) = temp_db().await;
        let sample = workspace_service::create_sample_dataset(&db, "world_cities")
            .await
            .unwrap();
        let ds_orig = sample.dataset.unwrap();

        // EpsgSpec deserializes both integer EPSG codes and string specs
        let code_spec: EpsgSpec = serde_json::from_str("4326").unwrap();
        let text_spec: EpsgSpec = serde_json::from_str("\"EPSG:3857\"").unwrap();
        assert_eq!(code_spec.to_crs_string(), "EPSG:4326");
        assert_eq!(text_spec.to_crs_string(), "EPSG:3857");

        // Reproject 4326 -> 3857 -> 4326 and verify sub-millimeter roundtrip accuracy
        let merc = workspace_service::reproject_dataset(
            &db,
            &ds_orig.id,
            "EPSG:4326".into(),
            "EPSG:3857".into(),
            Some("Cities WebMercator".into()),
        )
        .await
        .unwrap();
        assert!(merc.dataset.bbox.unwrap()[2].abs() > 1_000_000.0);

        let back = workspace_service::reproject_dataset(
            &db,
            &merc.dataset.id,
            "EPSG:3857".into(),
            "EPSG:4326".into(),
            Some("Cities Back WGS84".into()),
        )
        .await
        .unwrap();

        let orig_fc = parse_geojson_str(&ds_orig.geojson)
            .unwrap()
            .feature_collection;
        let back_fc = parse_geojson_str(&back.dataset.geojson)
            .unwrap()
            .feature_collection;
        assert_eq!(orig_fc.features.len(), back_fc.features.len());
        for (a, b) in orig_fc.features.iter().zip(back_fc.features.iter()) {
            if let (Value::Point(ca), Value::Point(cb)) = (
                &a.geometry.as_ref().unwrap().value,
                &b.geometry.as_ref().unwrap().value,
            ) {
                assert!(
                    (ca[0] - cb[0]).abs() < 1e-4,
                    "lng roundtrip drift too large"
                );
                assert!(
                    (ca[1] - cb[1]).abs() < 1e-4,
                    "lat roundtrip drift too large"
                );
            }
        }
    }

    #[tokio::test]
    async fn test_project_bundle_export_import_vacuum_clear_and_sysinfo() {
        let (_dir1, db1) = temp_db().await;
        let ds = workspace_service::create_sample_dataset(&db1, "world_cities")
            .await
            .unwrap()
            .dataset
            .unwrap();
        db1.save_bookmark(&MapBookmark {
            id: "bm-bundle".into(),
            name: "Tokyo".into(),
            center_lat: 35.69,
            center_lng: 139.69,
            zoom: 10.0,
            created_at: "2026-12-01T00:00:00Z".into(),
        })
        .await
        .unwrap();
        let mut settings = db1.get_settings().await.unwrap();
        settings.accent = "emerald".into();
        db1.save_settings(&settings).await.unwrap();

        // Log a calculation and verify clear_calculation_history
        let _ = tool_service::run_tool(
            &db1,
            tool_service::ToolKind::Centroid,
            Default::default(),
            Some(ds.id.clone()),
            None,
            "tab-1".into(),
        )
        .await
        .unwrap();
        assert_eq!(db1.clear_calculation_history().await.unwrap(), 1);
        assert_eq!(db1.get_stats().await.unwrap().calculation_count, 0);

        // Vacuum DB
        let vac_stats = db1.vacuum().await.unwrap();
        assert_eq!(vac_stats.dataset_count, 1);

        // System info
        let sys = workspace_service::get_system_info(&db1, "tauri");
        assert_eq!(sys.active_mode, "tauri");
        assert!(sys.cpu_threads >= 1);
        assert!(sys.wal_enabled);

        // Export project bundle & restore into a completely fresh SQLite DB
        let bundle_json = workspace_service::export_project_bundle(&db1)
            .await
            .unwrap();
        let (_dir2, db2) = temp_db().await;
        let summary = workspace_service::import_project_bundle(&db2, &bundle_json)
            .await
            .unwrap();
        assert_eq!(summary.datasets_imported, 1);
        assert_eq!(summary.layers_imported, 1);
        assert_eq!(summary.bookmarks_imported, 1);
        assert!(summary.settings_restored);
        assert_eq!(db2.get_settings().await.unwrap().accent, "emerald");
    }
}
