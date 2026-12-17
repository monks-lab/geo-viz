use crate::error::{AppError, AppResult};
use crate::gis::validate::{now_rfc3339, MAX_RASTER_CELLS, MAX_SQL_ROWS};
use crate::models::*;
use sqlx::{
    sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous},
    Column, Pool, Row, Sqlite, TypeInfo, ValueRef,
};
use std::path::PathBuf;
use std::time::Duration;

/// SQLite-backed application store. `sqlx::Pool` is already `Arc`-backed and
/// cheap to clone across Tauri state and background tasks.
#[derive(Clone)]
pub struct AppDb {
    pool: Pool<Sqlite>,
    ro_pool: Pool<Sqlite>,
    db_path: PathBuf,
    sqlite_version: String,
    wal_enabled: bool,
}

impl AppDb {
    /// Initialize SQLite persistence with a read-write pool and a dedicated
    /// kernel-enforced read-only pool for the SQL console.
    pub async fn init(app_data_dir: Option<PathBuf>) -> AppResult<Self> {
        let db_dir = app_data_dir.ok_or_else(|| {
            AppError::Storage("could not resolve application data directory".into())
        })?;
        tokio::fs::create_dir_all(&db_dir).await?;

        let db_path = db_dir.join("geoviz.db");

        // Build options directly from `Path` (never string-interpolate `sqlite://`
        // URLs, which breaks when user directories contain `#`, `?`, or `%`).
        let rw_options = SqliteConnectOptions::new()
            .filename(&db_path)
            .create_if_missing(true)
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
            .foreign_keys(true)
            .busy_timeout(Duration::from_secs(5));

        let pool = SqlitePoolOptions::new()
            .max_connections(5)
            .acquire_timeout(Duration::from_secs(5))
            .connect_with(rw_options)
            .await?;

        let sqlite_version: String = sqlx::query_scalar("SELECT sqlite_version()")
            .fetch_one(&pool)
            .await
            .unwrap_or_else(|_| "unknown".to_string());

        let journal_mode: String = sqlx::query_scalar("PRAGMA journal_mode")
            .fetch_one(&pool)
            .await
            .unwrap_or_default();
        let wal_enabled = journal_mode.eq_ignore_ascii_case("wal");

        // Run migrations before opening the read-only pool so schema exists.
        run_migrations(&pool).await?;

        let ro_options = SqliteConnectOptions::new()
            .filename(&db_path)
            .read_only(true)
            .pragma("query_only", "ON")
            .busy_timeout(Duration::from_secs(5));

        let ro_pool = SqlitePoolOptions::new()
            .max_connections(4)
            .acquire_timeout(Duration::from_secs(5))
            .connect_with(ro_options)
            .await?;

        tracing::info!(
            sqlite_version = %sqlite_version,
            wal_enabled,
            "SQLite database initialized"
        );

        Ok(Self {
            pool,
            ro_pool,
            db_path,
            sqlite_version,
            wal_enabled,
        })
    }

    pub fn sqlite_version(&self) -> &str {
        &self.sqlite_version
    }

    pub fn wal_enabled(&self) -> bool {
        self.wal_enabled
    }

    pub fn db_path(&self) -> &std::path::Path {
        &self.db_path
    }

    // -----------------------------------------------------------------------
    // Atomic dataset + layer provisioning
    // -----------------------------------------------------------------------

    /// Persist a dataset and its provisioned map layer atomically in one transaction.
    pub async fn save_dataset_and_layer(
        &self,
        dataset: &DatasetDetail,
        layer: &Layer,
    ) -> AppResult<()> {
        let geom_types_json = serde_json::to_string(&dataset.geom_types)?;
        let bbox_json = serialize_bbox(&dataset.bbox)?;
        let schema_json = serde_json::to_string(&dataset.properties_schema)?;
        let style_json = serde_json::to_string(&layer.style)?;

        let mut tx = self.pool.begin().await?;

        sqlx::query(
            r#"
            INSERT INTO datasets (id, name, format, feature_count, geom_types, bbox, properties_schema, geojson, created_at, updated_at)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                format = excluded.format,
                feature_count = excluded.feature_count,
                geom_types = excluded.geom_types,
                bbox = excluded.bbox,
                properties_schema = excluded.properties_schema,
                geojson = excluded.geojson,
                updated_at = excluded.updated_at
            "#,
        )
        .bind(&dataset.id)
        .bind(&dataset.name)
        .bind(&dataset.format)
        .bind(dataset.feature_count as i64)
        .bind(&geom_types_json)
        .bind(&bbox_json)
        .bind(&schema_json)
        .bind(&dataset.geojson)
        .bind(&dataset.created_at)
        .bind(&dataset.updated_at)
        .execute(&mut *tx)
        .await?;

        sqlx::query(
            r#"
            INSERT INTO layers (id, dataset_id, name, is_visible, opacity, style, z_index, created_at)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?)
            ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                is_visible = excluded.is_visible,
                opacity = excluded.opacity,
                style = excluded.style,
                z_index = excluded.z_index
            "#,
        )
        .bind(&layer.id)
        .bind(&layer.dataset_id)
        .bind(&layer.name)
        .bind(if layer.is_visible { 1 } else { 0 })
        .bind(layer.opacity.clamp(0.0, 1.0))
        .bind(&style_json)
        .bind(layer.z_index)
        .bind(&layer.created_at)
        .execute(&mut *tx)
        .await?;

        tx.commit().await?;
        Ok(())
    }

    // -----------------------------------------------------------------------
    // Datasets
    // -----------------------------------------------------------------------

    pub async fn save_dataset(&self, dataset: &DatasetDetail) -> AppResult<()> {
        if dataset.id.trim().is_empty() {
            return Err(AppError::Validation("dataset id cannot be empty".into()));
        }
        if dataset.name.trim().is_empty() {
            return Err(AppError::Validation("dataset name cannot be empty".into()));
        }
        let geom_types_json = serde_json::to_string(&dataset.geom_types)?;
        let bbox_json = serialize_bbox(&dataset.bbox)?;
        let schema_json = serde_json::to_string(&dataset.properties_schema)?;

        sqlx::query(
            r#"
            INSERT INTO datasets (id, name, format, feature_count, geom_types, bbox, properties_schema, geojson, created_at, updated_at)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
            ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                format = excluded.format,
                feature_count = excluded.feature_count,
                geom_types = excluded.geom_types,
                bbox = excluded.bbox,
                properties_schema = excluded.properties_schema,
                geojson = excluded.geojson,
                updated_at = excluded.updated_at
            "#,
        )
        .bind(&dataset.id)
        .bind(&dataset.name)
        .bind(&dataset.format)
        .bind(dataset.feature_count as i64)
        .bind(&geom_types_json)
        .bind(&bbox_json)
        .bind(&schema_json)
        .bind(&dataset.geojson)
        .bind(&dataset.created_at)
        .bind(&dataset.updated_at)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    pub async fn list_datasets(&self) -> AppResult<Vec<DatasetSummary>> {
        let rows = sqlx::query(
            "SELECT id, name, format, feature_count, geom_types, bbox, properties_schema, created_at, updated_at FROM datasets ORDER BY created_at DESC",
        )
        .fetch_all(&self.pool)
        .await?;

        rows.iter()
            .map(|r| {
                Ok(DatasetSummary {
                    id: r.get("id"),
                    name: r.get("name"),
                    format: r.get("format"),
                    feature_count: non_negative_usize(r.get::<i64, _>("feature_count")),
                    geom_types: parse_json_or_default(&r.get::<String, _>("geom_types")),
                    bbox: r
                        .get::<Option<String>, _>("bbox")
                        .and_then(|s| serde_json::from_str(&s).ok()),
                    properties_schema: parse_json_or_default(
                        &r.get::<String, _>("properties_schema"),
                    ),
                    created_at: r.get("created_at"),
                    updated_at: r.get("updated_at"),
                })
            })
            .collect()
    }

    pub async fn list_dataset_details(&self) -> AppResult<Vec<DatasetDetail>> {
        let rows = sqlx::query(
            "SELECT id, name, format, feature_count, geom_types, bbox, properties_schema, geojson, created_at, updated_at FROM datasets ORDER BY created_at ASC",
        )
        .fetch_all(&self.pool)
        .await?;

        rows.iter()
            .map(|r| {
                Ok(DatasetDetail {
                    id: r.get("id"),
                    name: r.get("name"),
                    format: r.get("format"),
                    feature_count: non_negative_usize(r.get::<i64, _>("feature_count")),
                    geom_types: parse_json_or_default(&r.get::<String, _>("geom_types")),
                    bbox: r
                        .get::<Option<String>, _>("bbox")
                        .and_then(|s| serde_json::from_str(&s).ok()),
                    properties_schema: parse_json_or_default(
                        &r.get::<String, _>("properties_schema"),
                    ),
                    geojson: r.get("geojson"),
                    created_at: r.get("created_at"),
                    updated_at: r.get("updated_at"),
                })
            })
            .collect()
    }

    pub async fn get_dataset_detail(&self, id: &str) -> AppResult<Option<DatasetDetail>> {
        let row = sqlx::query(
            "SELECT id, name, format, feature_count, geom_types, bbox, properties_schema, geojson, created_at, updated_at FROM datasets WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;

        row.map(|r| {
            Ok(DatasetDetail {
                id: r.get("id"),
                name: r.get("name"),
                format: r.get("format"),
                feature_count: non_negative_usize(r.get::<i64, _>("feature_count")),
                geom_types: parse_json_or_default(&r.get::<String, _>("geom_types")),
                bbox: r
                    .get::<Option<String>, _>("bbox")
                    .and_then(|s| serde_json::from_str(&s).ok()),
                properties_schema: parse_json_or_default(&r.get::<String, _>("properties_schema")),
                geojson: r.get("geojson"),
                created_at: r.get("created_at"),
                updated_at: r.get("updated_at"),
            })
        })
        .transpose()
    }

    /// Delete a dataset; dependent layers cascade via foreign keys.
    pub async fn delete_dataset(&self, id: &str) -> AppResult<bool> {
        let res = sqlx::query("DELETE FROM datasets WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() > 0)
    }

    // -----------------------------------------------------------------------
    // Layers
    // -----------------------------------------------------------------------

    pub async fn next_layer_z_index(&self) -> AppResult<i32> {
        let next: i64 = sqlx::query_scalar("SELECT COALESCE(MAX(z_index), -1) + 1 FROM layers")
            .fetch_one(&self.pool)
            .await?;
        Ok(next.clamp(0, i32::MAX as i64) as i32)
    }

    pub async fn save_layer(&self, layer: &Layer) -> AppResult<()> {
        if layer.id.trim().is_empty() || layer.dataset_id.trim().is_empty() {
            return Err(AppError::Validation(
                "layer id and dataset_id cannot be empty".into(),
            ));
        }
        if !layer.opacity.is_finite() {
            return Err(AppError::Validation("layer opacity must be finite".into()));
        }
        let style_json = serde_json::to_string(&layer.style)?;

        sqlx::query(
            r#"
            INSERT INTO layers (id, dataset_id, name, is_visible, opacity, style, z_index, created_at)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?)
            ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                is_visible = excluded.is_visible,
                opacity = excluded.opacity,
                style = excluded.style,
                z_index = excluded.z_index
            "#,
        )
        .bind(&layer.id)
        .bind(&layer.dataset_id)
        .bind(&layer.name)
        .bind(if layer.is_visible { 1 } else { 0 })
        .bind(layer.opacity.clamp(0.0, 1.0))
        .bind(&style_json)
        .bind(layer.z_index)
        .bind(&layer.created_at)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    pub async fn list_layers(&self) -> AppResult<Vec<Layer>> {
        let rows = sqlx::query(
            "SELECT id, dataset_id, name, is_visible, opacity, style, z_index, created_at FROM layers ORDER BY z_index ASC, created_at ASC",
        )
        .fetch_all(&self.pool)
        .await?;

        rows.iter()
            .map(|r| {
                Ok(Layer {
                    id: r.get("id"),
                    dataset_id: r.get("dataset_id"),
                    name: r.get("name"),
                    is_visible: r.get::<i64, _>("is_visible") == 1,
                    opacity: r.get("opacity"),
                    style: serde_json::from_str(&r.get::<String, _>("style")).unwrap_or_default(),
                    z_index: r.get("z_index"),
                    created_at: r.get("created_at"),
                })
            })
            .collect()
    }

    /// Reorder layers atomically: assigns sequential `z_index` values in the
    /// supplied order, preserving any unlisted layers at the end.
    pub async fn reorder_layers(&self, layer_ids: &[String]) -> AppResult<Vec<Layer>> {
        let mut tx = self.pool.begin().await?;
        let existing: Vec<String> =
            sqlx::query_scalar("SELECT id FROM layers ORDER BY z_index ASC, created_at ASC")
                .fetch_all(&mut *tx)
                .await?;

        let mut ordered: Vec<String> = Vec::with_capacity(existing.len());
        for id in layer_ids {
            if existing.contains(id) && !ordered.contains(id) {
                ordered.push(id.clone());
            }
        }
        for id in existing {
            if !ordered.contains(&id) {
                ordered.push(id);
            }
        }

        for (idx, id) in ordered.iter().enumerate() {
            sqlx::query("UPDATE layers SET z_index = ? WHERE id = ?")
                .bind(idx as i64)
                .bind(id)
                .execute(&mut *tx)
                .await?;
        }
        tx.commit().await?;
        self.list_layers().await
    }

    /// Delete a layer and atomically remove its dataset if no other layers reference it.
    pub async fn delete_layer_atomic(&self, id: &str) -> AppResult<DeleteLayerOutcome> {
        let mut tx = self.pool.begin().await?;

        let dataset_id: Option<String> =
            sqlx::query_scalar("SELECT dataset_id FROM layers WHERE id = ?")
                .bind(id)
                .fetch_optional(&mut *tx)
                .await?;

        let Some(ds_id) = dataset_id else {
            return Err(AppError::NotFound(format!("layer '{id}' was not found")));
        };

        sqlx::query("DELETE FROM layers WHERE id = ?")
            .bind(id)
            .execute(&mut *tx)
            .await?;

        let remaining: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM layers WHERE dataset_id = ?")
            .bind(&ds_id)
            .fetch_one(&mut *tx)
            .await?;

        let deleted_dataset_id = if remaining == 0 {
            sqlx::query("DELETE FROM datasets WHERE id = ?")
                .bind(&ds_id)
                .execute(&mut *tx)
                .await?;
            Some(ds_id)
        } else {
            None
        };

        tx.commit().await?;
        Ok(DeleteLayerOutcome {
            deleted_layer_id: id.to_string(),
            deleted_dataset_id,
        })
    }

    // -----------------------------------------------------------------------
    // Calculation tabs & history
    // -----------------------------------------------------------------------

    pub async fn save_tab(&self, tab: &CalculationTab) -> AppResult<()> {
        if tab.id.trim().is_empty() {
            return Err(AppError::Validation("tab id cannot be empty".into()));
        }
        sqlx::query(
            r#"
            INSERT INTO calculation_tabs (id, title, active_tool, created_at, updated_at)
            VALUES (?, ?, ?, ?, ?)
            ON CONFLICT(id) DO UPDATE SET
                title = excluded.title,
                active_tool = excluded.active_tool,
                updated_at = excluded.updated_at
            "#,
        )
        .bind(&tab.id)
        .bind(&tab.title)
        .bind(&tab.active_tool)
        .bind(&tab.created_at)
        .bind(&tab.updated_at)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    pub async fn list_tabs(&self) -> AppResult<Vec<CalculationTab>> {
        let rows = sqlx::query(
            "SELECT id, title, active_tool, created_at, updated_at FROM calculation_tabs ORDER BY created_at ASC",
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| CalculationTab {
                id: r.get("id"),
                title: r.get("title"),
                active_tool: r.get("active_tool"),
                created_at: r.get("created_at"),
                updated_at: r.get("updated_at"),
            })
            .collect())
    }

    pub async fn delete_tab(&self, id: &str) -> AppResult<bool> {
        let res = sqlx::query("DELETE FROM calculation_tabs WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() > 0)
    }

    pub async fn log_calculation(&self, history: &CalculationHistory) -> AppResult<()> {
        sqlx::query(
            r#"
            INSERT INTO calculations (id, tab_id, tool_name, parameters_json, result_summary_json, execution_time_ms, created_at)
            VALUES (?, ?, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(&history.id)
        .bind(&history.tab_id)
        .bind(&history.tool_name)
        .bind(&history.parameters_json)
        .bind(&history.result_summary_json)
        .bind(history.execution_time_ms)
        .bind(&history.created_at)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    pub async fn list_calculations(&self, limit: i64) -> AppResult<Vec<CalculationHistory>> {
        let rows = sqlx::query(
            r#"
            SELECT id, tab_id, tool_name, parameters_json, result_summary_json, execution_time_ms, created_at
            FROM calculations
            ORDER BY created_at DESC
            LIMIT ?
            "#,
        )
        .bind(limit.clamp(1, 200))
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .iter()
            .map(|r| CalculationHistory {
                id: r.get("id"),
                tab_id: r.get("tab_id"),
                tool_name: r.get("tool_name"),
                parameters_json: r.get("parameters_json"),
                result_summary_json: r.get("result_summary_json"),
                execution_time_ms: r.get("execution_time_ms"),
                created_at: r.get("created_at"),
            })
            .collect())
    }

    pub async fn clear_calculation_history(&self) -> AppResult<usize> {
        let res = sqlx::query("DELETE FROM calculations")
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() as usize)
    }

    // -----------------------------------------------------------------------
    // Spatial bookmarks
    // -----------------------------------------------------------------------

    pub async fn save_bookmark(&self, bookmark: &MapBookmark) -> AppResult<()> {
        if bookmark.id.trim().is_empty() || bookmark.name.trim().is_empty() {
            return Err(AppError::Validation(
                "bookmark id and name cannot be empty".into(),
            ));
        }
        if !bookmark.center_lat.is_finite()
            || !bookmark.center_lng.is_finite()
            || !bookmark.zoom.is_finite()
        {
            return Err(AppError::Validation(
                "bookmark coordinates and zoom must be finite".into(),
            ));
        }
        sqlx::query(
            r#"
            INSERT INTO bookmarks (id, name, center_lat, center_lng, zoom, created_at)
            VALUES (?, ?, ?, ?, ?, ?)
            ON CONFLICT(id) DO UPDATE SET
                name = excluded.name,
                center_lat = excluded.center_lat,
                center_lng = excluded.center_lng,
                zoom = excluded.zoom
            "#,
        )
        .bind(&bookmark.id)
        .bind(&bookmark.name)
        .bind(bookmark.center_lat)
        .bind(bookmark.center_lng)
        .bind(bookmark.zoom)
        .bind(&bookmark.created_at)
        .execute(&self.pool)
        .await?;

        Ok(())
    }

    pub async fn list_bookmarks(&self) -> AppResult<Vec<MapBookmark>> {
        let rows = sqlx::query(
            "SELECT id, name, center_lat, center_lng, zoom, created_at FROM bookmarks ORDER BY created_at DESC",
        )
        .fetch_all(&self.pool)
        .await?;

        Ok(rows
            .into_iter()
            .map(|r| MapBookmark {
                id: r.get("id"),
                name: r.get("name"),
                center_lat: r.get("center_lat"),
                center_lng: r.get("center_lng"),
                zoom: r.get("zoom"),
                created_at: r.get("created_at"),
            })
            .collect())
    }

    pub async fn delete_bookmark(&self, id: &str) -> AppResult<bool> {
        let res = sqlx::query("DELETE FROM bookmarks WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() > 0)
    }

    // -----------------------------------------------------------------------
    // Application settings (v4)
    // -----------------------------------------------------------------------

    pub async fn get_settings(&self) -> AppResult<AppSettings> {
        let raw: Option<String> =
            sqlx::query_scalar("SELECT value FROM settings WHERE key = 'app_settings'")
                .fetch_optional(&self.pool)
                .await?;
        match raw {
            Some(json) => Ok(serde_json::from_str::<AppSettings>(&json).unwrap_or_default()),
            None => Ok(AppSettings::default()),
        }
    }

    pub async fn save_settings(&self, settings: &AppSettings) -> AppResult<AppSettings> {
        let sanitized = sanitize_settings(settings);
        let json = serde_json::to_string(&sanitized)?;
        let now = now_rfc3339();
        sqlx::query(
            r#"
            INSERT INTO settings (key, value, updated_at)
            VALUES ('app_settings', ?, ?)
            ON CONFLICT(key) DO UPDATE SET
                value = excluded.value,
                updated_at = excluded.updated_at
            "#,
        )
        .bind(&json)
        .bind(&now)
        .execute(&self.pool)
        .await?;
        Ok(sanitized)
    }

    pub async fn reset_settings(&self) -> AppResult<AppSettings> {
        let defaults = AppSettings::default();
        self.save_settings(&defaults).await
    }

    // -----------------------------------------------------------------------
    // Raster grids (Spatial Analyst inputs)
    // -----------------------------------------------------------------------

    pub async fn save_raster(&self, summary: &RasterSummary, data: &[f64]) -> AppResult<()> {
        let expected = summary
            .width
            .checked_mul(summary.height)
            .ok_or_else(|| AppError::Validation("raster dimensions overflow".into()))?;
        if expected == 0 || expected > MAX_RASTER_CELLS {
            return Err(AppError::Validation(format!(
                "raster cell count {expected} out of bounds (1..={MAX_RASTER_CELLS})"
            )));
        }
        if data.len() != expected {
            return Err(AppError::Validation(format!(
                "raster data length {} does not match {}x{} ({expected})",
                data.len(),
                summary.width,
                summary.height
            )));
        }

        let bytes: Vec<u8> = data.iter().flat_map(|v| v.to_le_bytes()).collect();
        let nodata = summary.nodata.filter(|v| v.is_finite());

        sqlx::query(
            r#"
            INSERT OR REPLACE INTO rasters (id, name, width, height, cell_size_m, bbox, data, nodata, created_at)
            VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
            "#,
        )
        .bind(&summary.id)
        .bind(&summary.name)
        .bind(summary.width as i64)
        .bind(summary.height as i64)
        .bind(summary.cell_size_m)
        .bind(serde_json::to_string(&summary.bbox)?)
        .bind(bytes)
        .bind(nodata)
        .bind(&summary.created_at)
        .execute(&self.pool)
        .await?;
        Ok(())
    }

    pub async fn list_rasters(&self) -> AppResult<Vec<RasterSummary>> {
        let rows = sqlx::query(
            "SELECT id, name, width, height, cell_size_m, bbox, nodata, created_at FROM rasters ORDER BY created_at DESC",
        )
        .fetch_all(&self.pool)
        .await?;
        Ok(rows
            .iter()
            .map(|r| RasterSummary {
                id: r.get("id"),
                name: r.get("name"),
                width: non_negative_usize(r.get::<i64, _>("width")),
                height: non_negative_usize(r.get::<i64, _>("height")),
                cell_size_m: r.get("cell_size_m"),
                bbox: serde_json::from_str(&r.get::<String, _>("bbox")).unwrap_or_default(),
                nodata: r.try_get("nodata").ok().flatten(),
                created_at: r.get("created_at"),
            })
            .collect())
    }

    /// Load a raster grid; returns None when the id is unknown.
    pub async fn get_raster(&self, id: &str) -> AppResult<Option<RasterPayload>> {
        let row = sqlx::query(
            "SELECT id, name, width, height, cell_size_m, bbox, data, nodata, created_at FROM rasters WHERE id = ?",
        )
        .bind(id)
        .fetch_optional(&self.pool)
        .await?;
        let Some(r) = row else { return Ok(None) };

        let width = non_negative_usize(r.get::<i64, _>("width"));
        let height = non_negative_usize(r.get::<i64, _>("height"));
        let bytes: Vec<u8> = r.get("data");
        if !bytes.len().is_multiple_of(8) {
            return Err(AppError::Database(
                "stored raster blob is corrupted (byte alignment)".into(),
            ));
        }
        let data: Vec<f64> = bytes
            .as_chunks::<8>()
            .0
            .iter()
            .map(|&c| f64::from_le_bytes(c))
            .collect();
        let expected = width.saturating_mul(height);
        if data.len() != expected {
            return Err(AppError::Database(format!(
                "stored raster blob length {} does not match {}x{}",
                data.len(),
                width,
                height
            )));
        }

        Ok(Some(RasterPayload {
            summary: RasterSummary {
                id: r.get("id"),
                name: r.get("name"),
                width,
                height,
                cell_size_m: r.get("cell_size_m"),
                bbox: serde_json::from_str(&r.get::<String, _>("bbox")).unwrap_or_default(),
                nodata: r.try_get("nodata").ok().flatten(),
                created_at: r.get("created_at"),
            },
            data,
        }))
    }

    pub async fn delete_raster(&self, id: &str) -> AppResult<bool> {
        let res = sqlx::query("DELETE FROM rasters WHERE id = ?")
            .bind(id)
            .execute(&self.pool)
            .await?;
        Ok(res.rows_affected() > 0)
    }

    // -----------------------------------------------------------------------
    // Read-only SQL console (kernel-enforced read-only pool + single statement
    // + 5,000-row cap + 5-second timeout)
    // -----------------------------------------------------------------------

    pub async fn execute_sql_query(&self, sql: &str) -> AppResult<SqlQueryResult> {
        let start = std::time::Instant::now();
        let cleaned = validate_readonly_sql(sql)?;
        let is_explain = leading_keyword(&cleaned).eq_ignore_ascii_case("EXPLAIN");

        // Enforce row cap in SQLite itself for SELECT/WITH queries so large
        // scans stop immediately at MAX_SQL_ROWS + 1.
        let exec_sql = if is_explain {
            cleaned.clone()
        } else {
            format!("SELECT * FROM ({cleaned}) LIMIT {}", MAX_SQL_ROWS + 1)
        };

        let fetch_future = sqlx::query(sqlx::AssertSqlSafe(exec_sql)).fetch_all(&self.ro_pool);
        let rows = tokio::time::timeout(Duration::from_secs(5), fetch_future)
            .await
            .map_err(|_| AppError::Timeout("SQL query exceeded 5-second limit".into()))??;

        let elapsed = start.elapsed().as_millis() as i64;

        if rows.is_empty() {
            return Ok(SqlQueryResult {
                columns: Vec::new(),
                rows: Vec::new(),
                row_count: 0,
                truncated: false,
                execution_time_ms: elapsed,
            });
        }

        let truncated = rows.len() > MAX_SQL_ROWS;
        let visible_rows = if truncated {
            &rows[..MAX_SQL_ROWS]
        } else {
            &rows[..]
        };

        let columns: Vec<String> = visible_rows[0]
            .columns()
            .iter()
            .map(|c| c.name().to_string())
            .collect();

        let result_rows: Vec<Vec<serde_json::Value>> = visible_rows
            .iter()
            .map(|r| (0..columns.len()).map(|i| cell_to_json(r, i)).collect())
            .collect();

        Ok(SqlQueryResult {
            row_count: result_rows.len(),
            rows: result_rows,
            columns,
            truncated,
            execution_time_ms: elapsed,
        })
    }

    // -----------------------------------------------------------------------
    // Database stats & maintenance
    // -----------------------------------------------------------------------

    pub async fn get_stats(&self) -> AppResult<DatabaseStats> {
        let dataset_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM datasets")
            .fetch_one(&self.pool)
            .await?;
        let layer_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM layers")
            .fetch_one(&self.pool)
            .await?;
        let raster_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM rasters")
            .fetch_one(&self.pool)
            .await?;
        let calculation_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM calculations")
            .fetch_one(&self.pool)
            .await?;
        let tab_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM calculation_tabs")
            .fetch_one(&self.pool)
            .await?;
        let bookmark_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM bookmarks")
            .fetch_one(&self.pool)
            .await?;

        let main_bytes = tokio::fs::metadata(&self.db_path)
            .await
            .map(|m| m.len())
            .unwrap_or(0);
        let wal_path = PathBuf::from(format!("{}-wal", self.db_path.to_string_lossy()));
        let wal_bytes = tokio::fs::metadata(&wal_path)
            .await
            .map(|m| m.len())
            .unwrap_or(0);

        Ok(DatabaseStats {
            dataset_count: non_negative_usize(dataset_count),
            layer_count: non_negative_usize(layer_count),
            raster_count: non_negative_usize(raster_count),
            calculation_count: non_negative_usize(calculation_count),
            tab_count: non_negative_usize(tab_count),
            bookmark_count: non_negative_usize(bookmark_count),
            db_size_bytes: main_bytes.saturating_add(wal_bytes),
            wal_mode: self.wal_enabled,
            sqlite_version: self.sqlite_version.clone(),
        })
    }

    pub async fn vacuum(&self) -> AppResult<DatabaseStats> {
        let _ = sqlx::query("PRAGMA wal_checkpoint(TRUNCATE)")
            .execute(&self.pool)
            .await;
        sqlx::query("VACUUM").execute(&self.pool).await?;
        self.get_stats().await
    }
}

// ---------------------------------------------------------------------------
// Idempotent versioned migrations (preserves v3 geoviz.db seamlessly)
// ---------------------------------------------------------------------------

async fn run_migrations(pool: &Pool<Sqlite>) -> AppResult<()> {
    let ddl_statements = [
        r#"
        CREATE TABLE IF NOT EXISTS datasets (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            format TEXT NOT NULL,
            feature_count INTEGER NOT NULL,
            geom_types TEXT NOT NULL,
            bbox TEXT,
            properties_schema TEXT NOT NULL,
            geojson TEXT NOT NULL,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS layers (
            id TEXT PRIMARY KEY,
            dataset_id TEXT NOT NULL,
            name TEXT NOT NULL,
            is_visible INTEGER NOT NULL DEFAULT 1,
            opacity REAL NOT NULL DEFAULT 1.0,
            style TEXT NOT NULL,
            z_index INTEGER NOT NULL DEFAULT 0,
            created_at TEXT NOT NULL,
            FOREIGN KEY (dataset_id) REFERENCES datasets(id) ON DELETE CASCADE
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS calculation_tabs (
            id TEXT PRIMARY KEY,
            title TEXT NOT NULL,
            active_tool TEXT NOT NULL,
            created_at TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS calculations (
            id TEXT PRIMARY KEY,
            tab_id TEXT NOT NULL,
            tool_name TEXT NOT NULL,
            parameters_json TEXT NOT NULL,
            result_summary_json TEXT NOT NULL,
            execution_time_ms INTEGER NOT NULL,
            created_at TEXT NOT NULL
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS bookmarks (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            center_lat REAL NOT NULL,
            center_lng REAL NOT NULL,
            zoom REAL NOT NULL,
            created_at TEXT NOT NULL
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS rasters (
            id TEXT PRIMARY KEY,
            name TEXT NOT NULL,
            width INTEGER NOT NULL,
            height INTEGER NOT NULL,
            cell_size_m REAL NOT NULL,
            bbox TEXT NOT NULL,
            data BLOB NOT NULL,
            nodata REAL,
            created_at TEXT NOT NULL
        );
        "#,
        r#"
        CREATE TABLE IF NOT EXISTS settings (
            key TEXT PRIMARY KEY,
            value TEXT NOT NULL,
            updated_at TEXT NOT NULL
        );
        "#,
        "CREATE INDEX IF NOT EXISTS idx_layers_dataset_id ON layers(dataset_id);",
        "CREATE INDEX IF NOT EXISTS idx_layers_z_index ON layers(z_index);",
        "CREATE INDEX IF NOT EXISTS idx_calculations_created_at ON calculations(created_at DESC);",
    ];

    for ddl in ddl_statements {
        sqlx::query(ddl).execute(pool).await?;
    }

    // Additive column migration for v3 databases whose `rasters` table predates `nodata`.
    let raster_cols: Vec<String> = sqlx::query("PRAGMA table_info(rasters)")
        .fetch_all(pool)
        .await?
        .into_iter()
        .map(|r| r.get::<String, _>("name"))
        .collect();

    if !raster_cols.iter().any(|c| c.eq_ignore_ascii_case("nodata")) {
        sqlx::query("ALTER TABLE rasters ADD COLUMN nodata REAL")
            .execute(pool)
            .await?;
    }

    sqlx::query("PRAGMA user_version = 4").execute(pool).await?;
    Ok(())
}

// ---------------------------------------------------------------------------
// SQL Read-Only Validator
// ---------------------------------------------------------------------------

/// Strip leading comments/whitespace, reject stacked statements, reject PRAGMA
/// or mutating statements, and return the normalized single SQL statement
/// without a trailing semicolon.
pub fn validate_readonly_sql(raw: &str) -> AppResult<String> {
    if raw.len() > 64 * 1024 {
        return Err(AppError::Validation(
            "SQL query exceeds maximum length of 64 KiB".into(),
        ));
    }
    if raw.contains('\0') {
        return Err(AppError::Forbidden(
            "SQL query contains invalid null byte".into(),
        ));
    }

    // Scan tokens outside quoted literals and SQL comments.
    let bytes = raw.as_bytes();
    let len = bytes.len();
    let mut i = 0usize;
    let mut semicolon_pos: Option<usize> = None;
    let mut has_content_after_semi = false;
    let mut unquoted_tokens: Vec<String> = Vec::new();
    let mut first_code_byte: Option<usize> = None;

    while i < len {
        let b = bytes[i];
        // Whitespace
        if b.is_ascii_whitespace() {
            i += 1;
            continue;
        }
        // Line comment `-- ...`
        if b == b'-' && i + 1 < len && bytes[i + 1] == b'-' {
            i += 2;
            while i < len && bytes[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        // Block comment `/* ... */`
        if b == b'/' && i + 1 < len && bytes[i + 1] == b'*' {
            i += 2;
            let mut closed = false;
            while i + 1 < len {
                if bytes[i] == b'*' && bytes[i + 1] == b'/' {
                    i += 2;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                return Err(AppError::Parse("unterminated block comment in SQL".into()));
            }
            continue;
        }

        if semicolon_pos.is_some() {
            has_content_after_semi = true;
            break;
        }
        if first_code_byte.is_none() {
            first_code_byte = Some(i);
        }

        // Single-quoted string literal
        if b == b'\'' {
            i += 1;
            let mut closed = false;
            while i < len {
                if bytes[i] == b'\'' {
                    if i + 1 < len && bytes[i + 1] == b'\'' {
                        i += 2;
                        continue;
                    }
                    i += 1;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                return Err(AppError::Parse("unterminated string literal in SQL".into()));
            }
            continue;
        }

        // Double-quoted identifier
        if b == b'"' {
            i += 1;
            let mut closed = false;
            while i < len {
                if bytes[i] == b'"' {
                    if i + 1 < len && bytes[i + 1] == b'"' {
                        i += 2;
                        continue;
                    }
                    i += 1;
                    closed = true;
                    break;
                }
                i += 1;
            }
            if !closed {
                return Err(AppError::Parse(
                    "unterminated quoted identifier in SQL".into(),
                ));
            }
            continue;
        }

        // Semicolon separator
        if b == b';' {
            semicolon_pos = Some(i);
            i += 1;
            continue;
        }

        // Identifier / keyword
        if b.is_ascii_alphabetic() || b == b'_' {
            let start = i;
            while i < len && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                i += 1;
            }
            unquoted_tokens.push(raw[start..i].to_ascii_uppercase());
            continue;
        }

        i += 1;
    }

    if has_content_after_semi {
        return Err(AppError::Forbidden(
            "multiple SQL statements are not allowed in the SQL console".into(),
        ));
    }

    let Some(start_idx) = first_code_byte else {
        return Err(AppError::Parse("SQL query is empty".into()));
    };

    let first_kw = unquoted_tokens.first().map(String::as_str).unwrap_or("");
    if !matches!(first_kw, "SELECT" | "WITH" | "EXPLAIN") {
        return Err(AppError::Forbidden(
            "only read-only SELECT, WITH, and EXPLAIN statements are permitted (PRAGMA and write statements are blocked)".into(),
        ));
    }

    // Defense-in-depth: disallow mutating/system keywords anywhere outside quotes.
    const BLOCKED: &[&str] = &[
        "PRAGMA",
        "ATTACH",
        "DETACH",
        "INSERT",
        "UPDATE",
        "DELETE",
        "DROP",
        "ALTER",
        "CREATE",
        "REPLACE",
        "VACUUM",
        "REINDEX",
        "BEGIN",
        "COMMIT",
        "ROLLBACK",
        "SAVEPOINT",
        "LOAD_EXTENSION",
    ];
    for tok in &unquoted_tokens {
        if BLOCKED.contains(&tok.as_str()) {
            return Err(AppError::Forbidden(format!(
                "statement keyword '{tok}' is not allowed in the read-only SQL console"
            )));
        }
    }

    let end_idx = semicolon_pos.unwrap_or(len);
    Ok(raw[start_idx..end_idx].trim().to_string())
}

fn leading_keyword(sql: &str) -> &str {
    sql.split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .next()
        .unwrap_or("")
}

// ---------------------------------------------------------------------------
// Helpers
// ---------------------------------------------------------------------------

fn sanitize_settings(s: &AppSettings) -> AppSettings {
    let mut out = s.clone();
    if !matches!(out.theme.as_str(), "dark" | "light" | "system") {
        out.theme = "dark".into();
    }
    if !matches!(
        out.accent.as_str(),
        "ocean" | "emerald" | "amber" | "violet"
    ) {
        out.accent = "ocean".into();
    }
    if !matches!(out.density.as_str(), "compact" | "comfortable") {
        out.density = "comfortable".into();
    }
    if !matches!(out.animations.as_str(), "full" | "reduced" | "off") {
        out.animations = "full".into();
    }
    out.font_scale = if out.font_scale.is_finite() {
        let normalized = if out.font_scale > 10.0 {
            out.font_scale / 100.0
        } else {
            out.font_scale
        };
        normalized.clamp(0.85, 1.35)
    } else {
        1.0
    };
    out.coord_format = out.coord_format.trim().to_ascii_lowercase();
    if !matches!(out.coord_format.as_str(), "dd" | "dms" | "utm") {
        out.coord_format = "dd".into();
    }
    out.unit_system = out.unit_system.trim().to_ascii_lowercase();
    if !matches!(out.unit_system.as_str(), "metric" | "imperial" | "nautical") {
        out.unit_system = "metric".into();
    }
    out.three_exaggeration = if out.three_exaggeration.is_finite() {
        out.three_exaggeration.clamp(0.1, 20.0)
    } else {
        1.5
    };
    out.three_max_pixel_ratio = if out.three_max_pixel_ratio.is_finite() {
        out.three_max_pixel_ratio.clamp(1.0, 3.0)
    } else {
        2.0
    };
    out.default_buffer_steps = out.default_buffer_steps.clamp(8, 128);
    out.max_preview_rows = out.max_preview_rows.clamp(25, 5_000);
    out
}

fn serialize_bbox(bbox: &Option<[f64; 4]>) -> AppResult<Option<String>> {
    match bbox {
        None => Ok(None),
        Some(b) => {
            if !b.iter().all(|v| v.is_finite()) {
                return Err(AppError::Validation(
                    "dataset bbox contains non-finite coordinates".into(),
                ));
            }
            Ok(Some(serde_json::to_string(b)?))
        }
    }
}

fn non_negative_usize(v: i64) -> usize {
    usize::try_from(v.max(0)).unwrap_or(0)
}

fn parse_json_or_default<T: serde::de::DeserializeOwned + Default>(json: &str) -> T {
    serde_json::from_str(json).unwrap_or_default()
}

fn cell_to_json(row: &sqlx::sqlite::SqliteRow, i: usize) -> serde_json::Value {
    if let Ok(raw) = row.try_get_raw(i) {
        if raw.is_null() {
            return serde_json::Value::Null;
        }
    }
    match row.column(i).type_info().name() {
        "INTEGER" => row
            .try_get::<i64, _>(i)
            .map(serde_json::Value::from)
            .unwrap_or(serde_json::Value::Null),
        "REAL" => row
            .try_get::<f64, _>(i)
            .ok()
            .filter(|v| v.is_finite())
            .map(serde_json::Value::from)
            .unwrap_or(serde_json::Value::Null),
        "BOOLEAN" => row
            .try_get::<bool, _>(i)
            .map(serde_json::Value::from)
            .unwrap_or(serde_json::Value::Null),
        "BLOB" => row
            .try_get::<Vec<u8>, _>(i)
            .map(|b| serde_json::Value::String(format!("<BLOB {} bytes>", b.len())))
            .unwrap_or(serde_json::Value::Null),
        "TEXT" => row
            .try_get::<String, _>(i)
            .map(serde_json::Value::from)
            .unwrap_or(serde_json::Value::Null),
        _ => {
            // Dynamic SQLite expressions (COUNT(*), 1+2, COALESCE, NULL-affinity cols)
            if let Ok(v) = row.try_get::<i64, _>(i) {
                serde_json::Value::from(v)
            } else if let Ok(v) = row.try_get::<f64, _>(i) {
                if v.is_finite() {
                    serde_json::Value::from(v)
                } else {
                    serde_json::Value::Null
                }
            } else if let Ok(v) = row.try_get::<String, _>(i) {
                serde_json::Value::from(v)
            } else if let Ok(b) = row.try_get::<Vec<u8>, _>(i) {
                serde_json::Value::String(format!("<BLOB {} bytes>", b.len()))
            } else {
                serde_json::Value::Null
            }
        }
    }
}
