pub mod commands;
pub mod db;
pub mod error;
pub mod gis;
pub mod models;
pub mod services;

#[cfg(test)]
#[allow(clippy::module_inception)]
mod tests;

use db::AppDb;
use tauri::Manager;

/// Initialize structured tracing subscriber once.
pub fn init_tracing() {
    use tracing_subscriber::EnvFilter;
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info"));
    let _ = tracing_subscriber::fmt()
        .with_env_filter(filter)
        .with_target(false)
        .try_init();
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    init_tracing();

    let res = tauri::Builder::default()
        .setup(|app| {
            let app_data_dir = app.path().app_data_dir().map_err(|e| {
                tracing::error!(error = %e, "Failed to resolve OS app_data_dir");
                Box::<dyn std::error::Error>::from(format!(
                    "Failed to resolve application data directory: {e}"
                ))
            })?;
            let db =
                tauri::async_runtime::block_on(async { AppDb::init(Some(app_data_dir)).await })
                    .map_err(|e| {
                        tracing::error!(error = %e, "Failed to initialize SQLite database");
                        Box::<dyn std::error::Error>::from(e)
                    })?;
            app.manage(db);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            // Ingestion & provisioning
            commands::import_dataset,
            commands::add_result_layer,
            commands::import_raster,
            commands::list_rasters,
            commands::delete_raster,
            // Datasets
            commands::save_dataset,
            commands::list_datasets,
            commands::get_dataset,
            commands::delete_dataset,
            // Layers
            commands::save_layer,
            commands::list_layers,
            commands::delete_layer,
            commands::reorder_layers,
            // Calculation tabs & history
            commands::save_calculation_tab,
            commands::list_calculation_tabs,
            commands::delete_calculation_tab,
            commands::list_calculation_history,
            commands::clear_calculation_history,
            // SQL console, stats & maintenance
            commands::execute_sql_query,
            commands::get_database_stats,
            commands::vacuum_database,
            // Settings
            commands::get_settings,
            commands::save_settings,
            commands::reset_settings,
            // Format conversion & export
            commands::convert_format,
            commands::export_dataset,
            // Backend attribute table engine
            commands::query_dataset_features,
            commands::compute_column_stats,
            commands::edit_feature_properties,
            commands::delete_dataset_features,
            // Measurement, Symbology, 3D, Terrain, CRS, R-tree Search
            commands::measure_geometry,
            commands::compute_class_breaks,
            commands::generate_terrain_mesh,
            commands::generate_extrusion_mesh,
            commands::extract_elevation_profile,
            commands::generate_contours,
            commands::reproject_dataset,
            commands::query_nearest_features,
            commands::query_within_radius,
            // Workspace bundles, sample presets, diagnostics
            commands::export_project_bundle,
            commands::import_project_bundle,
            commands::create_sample_dataset,
            commands::get_system_info,
            // Bookmarks
            commands::save_bookmark,
            commands::list_bookmarks,
            commands::delete_bookmark,
            // Geoprocessing tools (32)
            commands::run_buffer_tool,
            commands::run_convex_hull_tool,
            commands::run_centroid_tool,
            commands::run_bounding_box_tool,
            commands::run_simplify_tool,
            commands::run_metrics_tool,
            commands::run_spatial_query_tool,
            commands::run_spatial_binning_tool,
            commands::run_distance_matrix_tool,
            commands::run_random_points_tool,
            commands::run_overlay_tool,
            commands::run_dissolve_tool,
            commands::run_spatial_join_tool,
            commands::run_mean_center_tool,
            commands::run_median_center_tool,
            commands::run_directional_mean_tool,
            commands::run_morans_i_tool,
            commands::run_getis_ord_tool,
            commands::run_ols_tool,
            commands::run_idw_tool,
            commands::run_kriging_tool,
            commands::run_shortest_path_tool,
            commands::run_service_area_tool,
            commands::run_od_matrix_tool,
            commands::run_topology_tool,
            commands::run_join_csv_tool,
            commands::run_slope_tool,
            commands::run_hillshade_tool,
            commands::run_raster_calculator_tool,
            commands::run_d8_tool,
            commands::run_zonal_stats_tool,
            commands::run_viewshed_tool,
        ])
        .run(tauri::generate_context!());

    if let Err(err) = res {
        tracing::error!(error = %err, "Tauri application terminated with error");
        std::process::exit(1);
    }
}
