use std::collections::{BTreeMap, BTreeSet};
use std::convert::Infallible;
use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use log::{debug, warn};
use serde::{Deserialize, Serialize};
use warp::Reply;

use crate::responses::{format_anyhow_chain, json_error_response};
use crate::state::AppState;
use crate::time::now_ms;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MapBounds {
    pub min_lat: f64,
    pub max_lat: f64,
    pub min_lon: f64,
    pub max_lon: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct MapTileLevel {
    pub zoom: u8,
    pub min_x: u32,
    pub max_x: u32,
    pub min_y: u32,
    pub max_y: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct MapView {
    pub id: String,
    pub name: String,
    pub center_lat: f64,
    pub center_lon: f64,
    pub radius_km: f64,
    pub min_zoom: u8,
    pub max_zoom: u8,
    pub created_at_ms: u64,
    pub tile_count: usize,
    #[serde(default)]
    pub tile_source_id: String,
    #[serde(default)]
    pub tile_source_name: String,
    pub tile_source: String,
    pub bounds: MapBounds,
    pub levels: Vec<MapTileLevel>,
    #[serde(default)]
    pub tiles: Vec<TileCoord>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MapViewsResponse {
    pub ok: bool,
    pub store_dir: String,
    pub views: Vec<MapView>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MapDebugResponse {
    pub ok: bool,
    pub store_dir: String,
    pub views: Vec<MapDebugView>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MapDebugView {
    pub id: String,
    pub name: String,
    pub center_lat: f64,
    pub center_lon: f64,
    pub tile_count: usize,
    pub zooms: Vec<u8>,
    pub sample_tiles: Vec<MapDebugTile>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MapDebugTile {
    pub z: u8,
    pub x: u32,
    pub y: u32,
    pub center_lat: f64,
    pub center_lon: f64,
    pub path: String,
    pub exists: bool,
    pub png: bool,
    pub image_type: Option<String>,
    pub valid: bool,
    pub size_bytes: Option<u64>,
    pub detail: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MapDownloadRequest {
    pub name: Option<String>,
    #[serde(default)]
    pub source: Option<String>,
    pub lat: f64,
    pub lon: f64,
    pub radius_km: Option<f64>,
    pub min_zoom: Option<u8>,
    pub max_zoom: Option<u8>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MapDownloadResponse {
    pub ok: bool,
    pub view: MapView,
    pub downloaded_tiles: usize,
    pub existing_tiles: usize,
    pub failed_tiles: usize,
    pub first_error: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MapTileDownloadPlan {
    pub source: String,
    pub z: u8,
    pub x: u32,
    pub y: u32,
    pub url: String,
    pub cached: bool,
}

#[derive(Debug, Clone, Serialize)]
pub struct MapDownloadPlanResponse {
    pub ok: bool,
    pub view: MapView,
    pub tiles: Vec<MapTileDownloadPlan>,
    pub existing_tiles: usize,
    pub missing_tiles: usize,
}

#[derive(Debug, Clone, Deserialize)]
pub struct MapCommitRequest {
    pub view: MapView,
}

#[derive(Debug, Clone, Serialize)]
pub struct MapCommitResponse {
    pub ok: bool,
    pub view: MapView,
    pub existing_tiles: usize,
    pub missing_tiles: usize,
}

#[derive(Debug, Clone, Serialize)]
pub struct MapTileUploadResponse {
    pub ok: bool,
    pub z: u8,
    pub x: u32,
    pub y: u32,
    pub size_bytes: usize,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct MapTileQuery {
    #[serde(default)]
    pub source: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
pub struct MapDeleteResponse {
    pub ok: bool,
    pub deleted_view: MapView,
    pub removed_tiles: usize,
    pub remaining_views: usize,
}

#[derive(Debug, Clone, Copy, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
pub struct TileCoord {
    pub z: u8,
    pub x: u32,
    pub y: u32,
}

pub const OPENSTREETMAP_MAP_TILE_SOURCE_ID: &str = "streets";
pub const OPENSTREETMAP_MAP_TILE_TEMPLATE: &str = "https://tile.openstreetmap.org/{z}/{x}/{y}.png";
pub const DEFAULT_MAP_TILE_SOURCE_ID: &str = OPENSTREETMAP_MAP_TILE_SOURCE_ID;
pub const DEFAULT_MAP_TILE_TEMPLATE: &str = OPENSTREETMAP_MAP_TILE_TEMPLATE;
pub const MAP_TILE_USER_AGENT: &str = "cfr-car-dashboard/0.1 offline-map-cache";
pub const MAX_MAP_ZOOM: u8 = 19;
pub const MAX_MAP_TILE_UPLOAD_BYTES: u64 = 1024 * 1024;
pub const PNG_SIGNATURE: &[u8; 8] = b"\x89PNG\r\n\x1a\n";
pub const JPEG_SIGNATURE: &[u8; 3] = b"\xff\xd8\xff";
pub const OSM_BLOCKED_HEADER: &str = "x-blocked";
pub const WEB_MERCATOR_MAX_LAT: f64 = 85.05112878;
pub const EARTH_KM_PER_DEG_LAT: f64 = 111.32;

#[derive(Debug, Clone, Copy)]
struct MapTileSource {
    id: &'static str,
    name: &'static str,
    template: &'static str,
}

const MAP_TILE_SOURCES: &[MapTileSource] = &[MapTileSource {
    id: OPENSTREETMAP_MAP_TILE_SOURCE_ID,
    name: "Streets",
    template: OPENSTREETMAP_MAP_TILE_TEMPLATE,
}];

#[derive(Debug, Clone)]
pub struct MapStoreConfig {
    pub root: PathBuf,
}

impl MapStoreConfig {
    pub fn views_path(&self) -> PathBuf {
        self.root.join("views.json")
    }

    pub fn tiles_dir(&self) -> PathBuf {
        self.root.join("tiles")
    }

    pub fn legacy_tile_path(&self, z: u8, x: u32, y: u32) -> PathBuf {
        self.tiles_dir()
            .join(z.to_string())
            .join(x.to_string())
            .join(format!("{y}.png"))
    }

    pub fn tile_path_for_source_id(&self, source_id: &str, z: u8, x: u32, y: u32) -> PathBuf {
        self.tiles_dir()
            .join(source_id)
            .join(z.to_string())
            .join(x.to_string())
            .join(format!("{y}.tile"))
    }

    pub fn tile_paths_for_source_id(&self, source_id: &str, z: u8, x: u32, y: u32) -> Vec<PathBuf> {
        let mut paths = vec![self.tile_path_for_source_id(source_id, z, x, y)];
        if source_id == OPENSTREETMAP_MAP_TILE_SOURCE_ID {
            paths.push(self.legacy_tile_path(z, x, y));
        }
        paths
    }
}

pub async fn load_map_views(config: &MapStoreConfig) -> Result<Vec<MapView>> {
    let mut views = load_stored_map_views(config).await?;
    for view in &mut views {
        hydrate_map_view_tiles(config, view).await?;
    }
    sort_map_views(&mut views);
    Ok(views)
}

async fn load_stored_map_views(config: &MapStoreConfig) -> Result<Vec<MapView>> {
    tokio::fs::create_dir_all(&config.root)
        .await
        .with_context(|| format!("creating map store '{}'", config.root.display()))?;

    let path = config.views_path();
    let raw = match tokio::fs::read_to_string(&path).await {
        Ok(raw) => raw,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => {
            return Err(error).with_context(|| format!("reading map views '{}'", path.display()));
        }
    };

    if raw.trim().is_empty() {
        return Ok(Vec::new());
    }

    let mut views = serde_json::from_str::<Vec<MapView>>(&raw)
        .with_context(|| format!("parsing map views '{}'", path.display()))?;
    views.retain_mut(|view| match normalize_map_view_source(view) {
        Ok(_) => true,
        Err(error) => {
            warn!(
                "ignoring unsupported cached map view '{}': {error}",
                view.name
            );
            false
        }
    });
    Ok(views)
}

fn sort_map_views(views: &mut [MapView]) {
    views.sort_by(|a, b| {
        b.created_at_ms
            .cmp(&a.created_at_ms)
            .then_with(|| a.name.cmp(&b.name))
    });
}

async fn write_map_views(config: &MapStoreConfig, views: &[MapView]) -> Result<()> {
    tokio::fs::create_dir_all(&config.root)
        .await
        .with_context(|| format!("creating map store '{}'", config.root.display()))?;

    let path = config.views_path();
    let tmp_path = path.with_extension("json.tmp");
    let data = serde_json::to_string_pretty(views).context("serializing map views")?;
    tokio::fs::write(&tmp_path, data)
        .await
        .with_context(|| format!("writing temporary map views '{}'", tmp_path.display()))?;
    tokio::fs::rename(&tmp_path, &path)
        .await
        .with_context(|| format!("committing map views '{}'", path.display()))?;
    Ok(())
}

pub async fn debug_map_cache(config: &MapStoreConfig) -> Result<MapDebugResponse> {
    let mut views = load_stored_map_views(config).await?;
    sort_map_views(&mut views);
    let mut debug_views = Vec::with_capacity(views.len());
    for view in views {
        let source = map_tile_source_for_view(&view)?;
        let declared_tiles = map_view_tiles(&view)?;
        let mut zooms = declared_tiles.iter().map(|tile| tile.z).collect::<Vec<_>>();
        zooms.sort_unstable();
        zooms.dedup();

        let mut sample_tiles = Vec::new();
        for tile in declared_tiles.iter().take(12) {
            let (path, data) = read_cached_map_tile_with_path(config, source, *tile)
                .await?
                .unwrap_or_else(|| {
                    (
                        config.tile_path_for_source_id(source.id, tile.z, tile.x, tile.y),
                        Vec::new(),
                    )
                });
            let data = if data.is_empty() { None } else { Some(data) };
            let exists = data.is_some();
            let size_bytes = data.as_ref().map(|data| data.len() as u64);
            let png = data
                .as_ref()
                .map(|data| data.starts_with(PNG_SIGNATURE))
                .unwrap_or(false);
            let image_type = data
                .as_deref()
                .and_then(|data| map_tile_image_type(data).ok())
                .map(str::to_string);
            let validation = data.as_deref().map(validate_map_tile_bytes).transpose();
            let valid = matches!(validation, Ok(Some(())));
            let detail = validation.err().map(|error| error.to_string());
            let (center_lat, center_lon) = tile_center_lat_lon(*tile);
            sample_tiles.push(MapDebugTile {
                z: tile.z,
                x: tile.x,
                y: tile.y,
                center_lat,
                center_lon,
                path: path.display().to_string(),
                exists,
                png,
                image_type,
                valid,
                size_bytes,
                detail,
            });
        }

        debug_views.push(MapDebugView {
            id: view.id,
            name: view.name,
            center_lat: view.center_lat,
            center_lon: view.center_lon,
            tile_count: view.tile_count,
            zooms,
            sample_tiles,
        });
    }

    Ok(MapDebugResponse {
        ok: true,
        store_dir: config.root.display().to_string(),
        views: debug_views,
    })
}

pub async fn plan_map_view(
    config: &MapStoreConfig,
    request: MapDownloadRequest,
) -> Result<MapDownloadPlanResponse> {
    let source = selected_map_tile_source(request.source.as_deref())?;
    let (view, tiles) = build_map_view(&request, source)?;

    let mut existing_tiles = 0usize;
    let mut planned_tiles = Vec::with_capacity(tiles.len());
    for tile in tiles {
        let cached = cached_map_tile_exists(config, source, tile).await;
        if cached {
            existing_tiles += 1;
        }
        planned_tiles.push(MapTileDownloadPlan {
            source: source.id.to_string(),
            z: tile.z,
            x: tile.x,
            y: tile.y,
            url: map_tile_url(source.template, tile),
            cached,
        });
    }
    let mut planned_view = view;
    planned_view.tiles = planned_tiles
        .iter()
        .map(|tile| TileCoord {
            z: tile.z,
            x: tile.x,
            y: tile.y,
        })
        .collect();

    let missing_tiles = planned_tiles.len().saturating_sub(existing_tiles);
    Ok(MapDownloadPlanResponse {
        ok: true,
        view: planned_view,
        tiles: planned_tiles,
        existing_tiles,
        missing_tiles,
    })
}

pub async fn commit_map_view(config: &MapStoreConfig, view: MapView) -> Result<MapCommitResponse> {
    let source = map_tile_source_for_view(&view)?;

    let request = MapDownloadRequest {
        name: Some(view.name.clone()),
        source: Some(source.id.to_string()),
        lat: view.center_lat,
        lon: view.center_lon,
        radius_km: Some(view.radius_km),
        min_zoom: Some(view.min_zoom),
        max_zoom: Some(view.max_zoom),
    };
    let (expected_view, tiles) = build_map_view(&request, source)?;

    let mut existing_tiles = 0usize;
    let mut cached_tiles = Vec::new();
    for tile in &tiles {
        if cached_map_tile_exists(config, source, *tile).await {
            existing_tiles += 1;
            cached_tiles.push(*tile);
        }
    }
    if existing_tiles == 0 {
        return Err(anyhow::anyhow!(
            "no map tiles are cached for this view; download at least one tile before saving"
        ));
    }

    let mut committed = view;
    committed.name = expected_view.name;
    committed.center_lat = expected_view.center_lat;
    committed.center_lon = expected_view.center_lon;
    committed.radius_km = expected_view.radius_km;
    committed.min_zoom = expected_view.min_zoom;
    committed.max_zoom = expected_view.max_zoom;
    committed.tile_source_id = expected_view.tile_source_id;
    committed.tile_source_name = expected_view.tile_source_name;
    committed.tile_source = expected_view.tile_source;
    committed.bounds = expected_view.bounds;
    committed.levels = tile_levels_from_tiles(&cached_tiles);
    committed.tiles = cached_tiles;
    committed.tile_count = existing_tiles;
    if committed.id.trim().is_empty() {
        committed.id = format!(
            "{}-{}",
            slugify_map_view_name(&committed.name),
            committed.created_at_ms
        );
    }

    let mut views = load_map_views(config).await?;
    views.retain(|existing| existing.id != committed.id);
    views.push(committed.clone());
    sort_map_views(&mut views);
    write_map_views(config, &views).await?;

    let missing_tiles = tiles.len().saturating_sub(existing_tiles);
    Ok(MapCommitResponse {
        ok: true,
        view: committed,
        existing_tiles,
        missing_tiles,
    })
}

pub async fn delete_map_view(config: &MapStoreConfig, view_id: &str) -> Result<MapDeleteResponse> {
    let trimmed_id = view_id.trim();
    if trimmed_id.is_empty() {
        return Err(anyhow::anyhow!("map view id cannot be empty"));
    }

    let mut views = load_stored_map_views(config).await?;
    let index = views
        .iter()
        .position(|view| view.id == trimmed_id)
        .ok_or_else(|| anyhow::anyhow!("map view '{trimmed_id}' not found"))?;
    let deleted_view = views.remove(index);
    let deleted_source = map_tile_source_for_view(&deleted_view)?;

    let mut remaining_tiles = BTreeSet::<(String, TileCoord)>::new();
    for view in &views {
        let source = map_tile_source_for_view(view)?;
        remaining_tiles.extend(
            map_view_tiles(view)?
                .into_iter()
                .map(|tile| (source.id.to_string(), tile)),
        );
    }

    sort_map_views(&mut views);
    write_map_views(config, &views).await?;

    let deleted_tiles = map_view_tiles(&deleted_view)?;
    let mut removed_tiles = 0usize;
    for tile in deleted_tiles {
        if remaining_tiles.contains(&(deleted_source.id.to_string(), tile)) {
            continue;
        }
        if remove_cached_map_tile(config, deleted_source, tile).await? {
            removed_tiles += 1;
        }
    }

    Ok(MapDeleteResponse {
        ok: true,
        deleted_view,
        removed_tiles,
        remaining_views: views.len(),
    })
}

pub async fn download_map_view(
    config: &MapStoreConfig,
    request: MapDownloadRequest,
) -> Result<MapDownloadResponse> {
    let source = selected_map_tile_source(request.source.as_deref())?;
    let (mut view, tiles) = build_map_view(&request, source)?;

    tokio::fs::create_dir_all(config.tiles_dir())
        .await
        .with_context(|| format!("creating map tile store '{}'", config.tiles_dir().display()))?;

    let client = build_map_tile_client()?;

    let mut downloaded_tiles = 0usize;
    let mut existing_tiles = 0usize;
    let mut failed_tiles = 0usize;
    let mut first_error = None::<String>;
    let mut cached_tiles = Vec::new();
    for tile in tiles {
        if cached_map_tile_exists(config, source, tile).await {
            existing_tiles += 1;
            cached_tiles.push(tile);
            continue;
        }

        let path = config.tile_path_for_source_id(source.id, tile.z, tile.x, tile.y);
        if let Err(error) = download_map_tile(&client, source.template, tile, &path).await {
            failed_tiles += 1;
            let error_text = format_anyhow_chain(&error);
            if first_error.is_none() {
                first_error = Some(error_text.clone());
            }
            warn!(
                "failed to download map tile z={} x={} y={}: {}",
                tile.z, tile.x, tile.y, error_text
            );
        } else {
            downloaded_tiles += 1;
            cached_tiles.push(tile);
        }
    }

    if downloaded_tiles + existing_tiles == 0 && failed_tiles > 0 {
        let detail = first_error
            .as_deref()
            .unwrap_or("provider returned no usable tile data");
        return Err(anyhow::anyhow!(
            "no map tiles could be downloaded from the configured tile source; first error: {detail}"
        ));
    }

    view.tile_count = cached_tiles.len();
    view.levels = tile_levels_from_tiles(&cached_tiles);
    view.tiles = cached_tiles;
    let mut views = load_map_views(config).await?;
    views.retain(|existing| existing.id != view.id);
    views.push(view.clone());
    sort_map_views(&mut views);
    write_map_views(config, &views).await?;

    Ok(MapDownloadResponse {
        ok: true,
        view,
        downloaded_tiles,
        existing_tiles,
        failed_tiles,
        first_error,
    })
}

async fn download_map_tile(
    client: &reqwest::Client,
    tile_template: &str,
    tile: TileCoord,
    path: &Path,
) -> Result<usize> {
    let Some(parent) = path.parent() else {
        return Err(anyhow::anyhow!("tile path has no parent"));
    };
    tokio::fs::create_dir_all(parent)
        .await
        .with_context(|| format!("creating tile directory '{}'", parent.display()))?;

    let url = map_tile_url(tile_template, tile);
    let response = client
        .get(&url)
        .send()
        .await
        .with_context(|| format!("requesting map tile '{url}'"))?;
    let status = response.status();
    if !status.is_success() {
        return Err(anyhow::anyhow!("map tile request returned HTTP {status}"));
    }
    if let Some(blocked) = response.headers().get(OSM_BLOCKED_HEADER) {
        let detail = blocked.to_str().unwrap_or("present");
        return Err(anyhow::anyhow!(
            "map tile provider blocked the request ({OSM_BLOCKED_HEADER}: {detail})"
        ));
    }
    let bytes = response
        .bytes()
        .await
        .with_context(|| format!("reading map tile '{url}'"))?;

    write_map_tile_bytes_to_path(path, bytes.as_ref()).await?;
    Ok(bytes.len())
}

fn build_map_tile_client() -> Result<reqwest::Client> {
    reqwest::Client::builder()
        .user_agent(MAP_TILE_USER_AGENT)
        .use_rustls_tls()
        .timeout(Duration::from_secs(20))
        .build()
        .context("building map tile HTTP client")
}

pub async fn write_map_tile_bytes(
    config: &MapStoreConfig,
    source: &MapTileSource,
    tile: TileCoord,
    data: &[u8],
) -> Result<()> {
    write_map_tile_bytes_to_path(
        &config.tile_path_for_source_id(source.id, tile.z, tile.x, tile.y),
        data,
    )
    .await
}

async fn write_map_tile_bytes_to_path(path: &Path, data: &[u8]) -> Result<()> {
    validate_map_tile_bytes(data)?;
    let Some(parent) = path.parent() else {
        return Err(anyhow::anyhow!("tile path has no parent"));
    };
    tokio::fs::create_dir_all(parent)
        .await
        .with_context(|| format!("creating tile directory '{}'", parent.display()))?;

    let tmp_path = path.with_extension("tmp");
    tokio::fs::write(&tmp_path, data)
        .await
        .with_context(|| format!("writing temporary tile '{}'", tmp_path.display()))?;
    if let Err(error) = tokio::fs::rename(&tmp_path, path).await {
        let _ = tokio::fs::remove_file(&tmp_path).await;
        return Err(error).with_context(|| format!("committing tile '{}'", path.display()));
    }
    Ok(())
}

async fn hydrate_map_view_tiles(config: &MapStoreConfig, view: &mut MapView) -> Result<()> {
    let source = normalize_map_view_source(view)?;
    let declared_tiles = map_view_tiles(view)?;
    let mut cached_tiles = Vec::new();
    for tile in declared_tiles {
        if cached_map_tile_exists(config, source, tile).await {
            cached_tiles.push(tile);
        }
    }

    view.tile_count = cached_tiles.len();
    view.levels = tile_levels_from_tiles(&cached_tiles);
    view.tiles = cached_tiles;
    Ok(())
}

async fn cached_map_tile_exists(
    config: &MapStoreConfig,
    source: &MapTileSource,
    tile: TileCoord,
) -> bool {
    matches!(
        read_cached_map_tile(config, source, tile).await,
        Ok(Some(_data))
    )
}

pub async fn read_cached_map_tile(
    config: &MapStoreConfig,
    source: &MapTileSource,
    tile: TileCoord,
) -> Result<Option<Vec<u8>>> {
    Ok(read_cached_map_tile_with_path(config, source, tile)
        .await?
        .map(|(_path, data)| data))
}

async fn read_cached_map_tile_with_path(
    config: &MapStoreConfig,
    source: &MapTileSource,
    tile: TileCoord,
) -> Result<Option<(PathBuf, Vec<u8>)>> {
    for path in config.tile_paths_for_source_id(source.id, tile.z, tile.x, tile.y) {
        let data = match tokio::fs::read(&path).await {
            Ok(data) => data,
            Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
            Err(error) => {
                return Err(error).with_context(|| format!("reading tile '{}'", path.display()));
            }
        };
        if let Err(error) = validate_map_tile_bytes(&data) {
            debug!(
                "ignoring invalid cached map tile source={} z={} x={} y={} at '{}': {error}",
                source.id,
                tile.z,
                tile.x,
                tile.y,
                path.display()
            );
            continue;
        }
        return Ok(Some((path, data)));
    }
    Ok(None)
}

async fn remove_cached_map_tile(
    config: &MapStoreConfig,
    source: &MapTileSource,
    tile: TileCoord,
) -> Result<bool> {
    let mut removed = false;
    for path in config.tile_paths_for_source_id(source.id, tile.z, tile.x, tile.y) {
        match tokio::fs::remove_file(&path).await {
            Ok(()) => {
                removed = true;
                cleanup_empty_tile_path_dirs(&path).await;
            }
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(error).with_context(|| {
                    format!(
                        "removing cached map tile source={} z={} x={} y={}",
                        source.id, tile.z, tile.x, tile.y
                    )
                });
            }
        }
    }
    Ok(removed)
}

async fn cleanup_empty_tile_path_dirs(path: &Path) {
    let mut current = path.parent();
    for _ in 0..3 {
        let Some(dir) = current else {
            return;
        };
        current = dir.parent();
        match tokio::fs::remove_dir(dir).await {
            Ok(()) => {}
            Err(error)
                if error.kind() == io::ErrorKind::NotFound
                    || error.kind() == io::ErrorKind::DirectoryNotEmpty => {}
            Err(error) => debug!(
                "failed to remove empty map tile dir '{}': {error}",
                dir.display()
            ),
        }
    }
}

fn validate_map_tile_bytes(data: &[u8]) -> Result<()> {
    if data.is_empty() {
        return Err(anyhow::anyhow!("tile data cannot be empty"));
    }
    map_tile_image_type(data)?;
    Ok(())
}

fn map_tile_image_type(data: &[u8]) -> Result<&'static str> {
    if data.starts_with(PNG_SIGNATURE) {
        return Ok("PNG");
    }
    if data.starts_with(JPEG_SIGNATURE) {
        return Ok("JPEG");
    }
    Err(anyhow::anyhow!("tile data is not a PNG or JPEG image"))
}

pub fn map_tile_content_type(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(PNG_SIGNATURE) {
        return Some("image/png");
    }
    if data.starts_with(JPEG_SIGNATURE) {
        return Some("image/jpeg");
    }
    None
}

fn map_view_tiles(view: &MapView) -> Result<BTreeSet<TileCoord>> {
    if !view.tiles.is_empty() {
        let mut tiles = BTreeSet::new();
        for tile in &view.tiles {
            if !valid_tile_coord(tile.z, tile.x, tile.y) {
                return Err(anyhow::anyhow!(
                    "map view '{}' references invalid cached tile z={} x={} y={}",
                    view.name,
                    tile.z,
                    tile.x,
                    tile.y
                ));
            }
            tiles.insert(*tile);
        }
        return Ok(tiles);
    }

    let mut tiles = BTreeSet::new();
    for level in &view.levels {
        if level.zoom > MAX_MAP_ZOOM {
            return Err(anyhow::anyhow!(
                "map view '{}' references unsupported zoom {}",
                view.name,
                level.zoom
            ));
        }

        let axis = tile_axis_count(level.zoom);
        if level.min_x >= axis
            || level.max_x >= axis
            || level.min_y >= axis
            || level.max_y >= axis
            || level.min_x > level.max_x
            || level.min_y > level.max_y
        {
            return Err(anyhow::anyhow!(
                "map view '{}' has invalid cached tile bounds at zoom {}",
                view.name,
                level.zoom
            ));
        }

        for x in level.min_x..=level.max_x {
            for y in level.min_y..=level.max_y {
                tiles.insert(TileCoord {
                    z: level.zoom,
                    x,
                    y,
                });
            }
        }
    }
    Ok(tiles)
}

fn tile_levels_from_tiles(tiles: &[TileCoord]) -> Vec<MapTileLevel> {
    let mut levels_by_zoom = BTreeMap::<u8, MapTileLevel>::new();
    for tile in tiles {
        levels_by_zoom
            .entry(tile.z)
            .and_modify(|level| {
                level.min_x = level.min_x.min(tile.x);
                level.max_x = level.max_x.max(tile.x);
                level.min_y = level.min_y.min(tile.y);
                level.max_y = level.max_y.max(tile.y);
            })
            .or_insert(MapTileLevel {
                zoom: tile.z,
                min_x: tile.x,
                max_x: tile.x,
                min_y: tile.y,
                max_y: tile.y,
            });
    }
    levels_by_zoom.into_values().collect()
}

fn build_map_view(
    request: &MapDownloadRequest,
    source: &MapTileSource,
) -> Result<(MapView, Vec<TileCoord>)> {
    validate_map_tile_template(source.template)?;

    let lat = request.lat;
    let lon = request.lon;
    if !lat.is_finite() || !lon.is_finite() {
        return Err(anyhow::anyhow!(
            "map center latitude and longitude must be finite"
        ));
    }
    if !(-WEB_MERCATOR_MAX_LAT..=WEB_MERCATOR_MAX_LAT).contains(&lat) {
        return Err(anyhow::anyhow!(
            "map center latitude must be between -{WEB_MERCATOR_MAX_LAT} and {WEB_MERCATOR_MAX_LAT}"
        ));
    }
    if !(-180.0..=180.0).contains(&lon) {
        return Err(anyhow::anyhow!(
            "map center longitude must be between -180 and 180"
        ));
    }

    let radius_km = request.radius_km.unwrap_or(2.0);
    if !radius_km.is_finite() || radius_km <= 0.0 || radius_km > 100.0 {
        return Err(anyhow::anyhow!(
            "map radius must be greater than 0km and no more than 100km"
        ));
    }

    let min_zoom = request.min_zoom.unwrap_or(14);
    let max_zoom = request.max_zoom.unwrap_or(17);
    if min_zoom > max_zoom {
        return Err(anyhow::anyhow!("minimum zoom cannot exceed maximum zoom"));
    }
    if max_zoom > MAX_MAP_ZOOM {
        return Err(anyhow::anyhow!("maximum zoom cannot exceed {MAX_MAP_ZOOM}"));
    }

    let lat_delta = radius_km / EARTH_KM_PER_DEG_LAT;
    let lon_scale = lat.to_radians().cos().abs().max(0.1);
    let lon_delta = radius_km / (EARTH_KM_PER_DEG_LAT * lon_scale);
    let bounds = MapBounds {
        min_lat: (lat - lat_delta).clamp(-WEB_MERCATOR_MAX_LAT, WEB_MERCATOR_MAX_LAT),
        max_lat: (lat + lat_delta).clamp(-WEB_MERCATOR_MAX_LAT, WEB_MERCATOR_MAX_LAT),
        min_lon: (lon - lon_delta).clamp(-180.0, 180.0),
        max_lon: (lon + lon_delta).clamp(-180.0, 180.0),
    };

    let mut levels = Vec::new();
    let mut tiles = Vec::new();
    for zoom in min_zoom..=max_zoom {
        let west_x = lon_to_tile_x(bounds.min_lon, zoom);
        let east_x = lon_to_tile_x(bounds.max_lon, zoom);
        let north_y = lat_to_tile_y(bounds.max_lat, zoom);
        let south_y = lat_to_tile_y(bounds.min_lat, zoom);
        let min_x = west_x.min(east_x);
        let max_x = west_x.max(east_x);
        let min_y = north_y.min(south_y);
        let max_y = north_y.max(south_y);

        levels.push(MapTileLevel {
            zoom,
            min_x,
            max_x,
            min_y,
            max_y,
        });

        for x in min_x..=max_x {
            for y in min_y..=max_y {
                tiles.push(TileCoord { z: zoom, x, y });
            }
        }
    }

    let name = clean_map_view_name(request.name.as_deref(), lat, lon);
    let created_at_ms = now_ms();
    let view = MapView {
        id: format!("{}-{created_at_ms}", slugify_map_view_name(&name)),
        name,
        center_lat: lat,
        center_lon: lon,
        radius_km,
        min_zoom,
        max_zoom,
        created_at_ms,
        tile_count: tiles.len(),
        tile_source_id: source.id.to_string(),
        tile_source_name: source.name.to_string(),
        tile_source: source.template.to_string(),
        bounds,
        levels,
        // The caller owns the tile list for download planning. The view is
        // hydrated or persisted separately, so duplicating it here is wasteful.
        tiles: Vec::new(),
    };
    Ok((view, tiles))
}

fn map_tile_source_for_id(source_id: &str) -> Option<&'static MapTileSource> {
    MAP_TILE_SOURCES
        .iter()
        .find(|source| source.id.eq_ignore_ascii_case(source_id.trim()))
}

fn map_tile_source_for_template(tile_template: &str) -> Option<&'static MapTileSource> {
    MAP_TILE_SOURCES
        .iter()
        .find(|source| source.template == tile_template.trim())
}

pub fn selected_map_tile_source(source_id: Option<&str>) -> Result<&'static MapTileSource> {
    let selected = source_id
        .map(str::trim)
        .filter(|source_id| !source_id.is_empty())
        .unwrap_or(DEFAULT_MAP_TILE_SOURCE_ID);

    let Some(source) = map_tile_source_for_id(selected) else {
        return Err(anyhow::anyhow!(
            "unknown map tile source '{selected}'; expected one of: {}",
            MAP_TILE_SOURCES
                .iter()
                .map(|source| source.id)
                .collect::<Vec<_>>()
                .join(", ")
        ));
    };
    if source.id == DEFAULT_MAP_TILE_SOURCE_ID && source.template != DEFAULT_MAP_TILE_TEMPLATE {
        return Err(anyhow::anyhow!("default map tile source is misconfigured"));
    }
    validate_map_tile_template(source.template)?;
    Ok(source)
}

fn map_tile_source_for_view(view: &MapView) -> Result<&'static MapTileSource> {
    if !view.tile_source_id.trim().is_empty() {
        if let Some(source) = map_tile_source_for_id(&view.tile_source_id) {
            return Ok(source);
        }
    }

    if let Some(source) = map_tile_source_for_template(&view.tile_source) {
        return Ok(source);
    }

    Err(anyhow::anyhow!(
        "map view '{}' uses unknown map tile source",
        view.name
    ))
}

fn normalize_map_view_source(view: &mut MapView) -> Result<&'static MapTileSource> {
    let source = map_tile_source_for_view(view)?;
    view.tile_source_id = source.id.to_string();
    view.tile_source_name = source.name.to_string();
    view.tile_source = source.template.to_string();
    Ok(source)
}

fn validate_map_tile_template(tile_template: &str) -> Result<()> {
    if tile_template.len() > 1024 {
        return Err(anyhow::anyhow!("tile source URL template is too long"));
    }
    if !tile_template.starts_with("https://") && !tile_template.starts_with("http://") {
        return Err(anyhow::anyhow!(
            "tile source URL template must use http or https"
        ));
    }
    if !tile_template.contains("{z}")
        || !tile_template.contains("{x}")
        || !tile_template.contains("{y}")
    {
        return Err(anyhow::anyhow!(
            "tile source URL template must contain {{z}}, {{x}}, and {{y}}"
        ));
    }
    Ok(())
}

fn map_tile_url(tile_template: &str, tile: TileCoord) -> String {
    tile_template
        .replace("{z}", &tile.z.to_string())
        .replace("{x}", &tile.x.to_string())
        .replace("{y}", &tile.y.to_string())
}

fn clean_map_view_name(input: Option<&str>, lat: f64, lon: f64) -> String {
    let value = input
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(|value| {
            value
                .chars()
                .filter(|ch| !ch.is_control())
                .take(80)
                .collect::<String>()
        })
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| format!("Map {lat:.5}, {lon:.5}"));
    value.trim().to_string()
}

fn slugify_map_view_name(name: &str) -> String {
    let mut slug = String::new();
    let mut last_was_dash = false;
    for ch in name.chars() {
        if ch.is_ascii_alphanumeric() {
            slug.push(ch.to_ascii_lowercase());
            last_was_dash = false;
        } else if !last_was_dash && !slug.is_empty() {
            slug.push('-');
            last_was_dash = true;
        }
    }
    while slug.ends_with('-') {
        slug.pop();
    }
    if slug.is_empty() {
        "map".to_string()
    } else {
        slug
    }
}

pub fn valid_tile_coord(z: u8, x: u32, y: u32) -> bool {
    if z > MAX_MAP_ZOOM {
        return false;
    }
    let axis = tile_axis_count(z);
    x < axis && y < axis
}

fn lon_to_tile_x(lon: f64, z: u8) -> u32 {
    let axis = f64::from(tile_axis_count(z));
    let raw = ((lon.clamp(-180.0, 180.0) + 180.0) / 360.0) * axis;
    raw.floor().clamp(0.0, axis - 1.0) as u32
}

fn lat_to_tile_y(lat: f64, z: u8) -> u32 {
    let axis = f64::from(tile_axis_count(z));
    let lat_rad = lat
        .clamp(-WEB_MERCATOR_MAX_LAT, WEB_MERCATOR_MAX_LAT)
        .to_radians();
    let mercator = (lat_rad.tan() + (1.0 / lat_rad.cos())).ln() / std::f64::consts::PI;
    let raw = ((1.0 - mercator) / 2.0) * axis;
    raw.floor().clamp(0.0, axis - 1.0) as u32
}

fn tile_center_lat_lon(tile: TileCoord) -> (f64, f64) {
    let axis = f64::from(tile_axis_count(tile.z));
    let lon = ((f64::from(tile.x) + 0.5) / axis) * 360.0 - 180.0;
    let n = std::f64::consts::PI - 2.0 * std::f64::consts::PI * (f64::from(tile.y) + 0.5) / axis;
    let lat = n.sinh().atan().to_degrees();
    (lat, lon)
}

fn tile_axis_count(z: u8) -> u32 {
    1u32 << z
}

pub async fn handle_map_views(state: AppState) -> Result<warp::reply::Response, Infallible> {
    match load_map_views(&state.map_store).await {
        Ok(views) => Ok(json_map_views_response(MapViewsResponse {
            ok: true,
            store_dir: state.map_store.root.display().to_string(),
            views,
        })),
        Err(error) => Ok(json_error_response(
            warp::http::StatusCode::BAD_REQUEST,
            &error.to_string(),
        )),
    }
}

pub async fn handle_map_debug(state: AppState) -> Result<warp::reply::Response, Infallible> {
    match debug_map_cache(&state.map_store).await {
        Ok(response) => Ok(json_map_debug_response(response)),
        Err(error) => Ok(json_error_response(
            warp::http::StatusCode::INTERNAL_SERVER_ERROR,
            &error.to_string(),
        )),
    }
}

pub async fn handle_create_map_view(
    request: MapDownloadRequest,
    state: AppState,
) -> Result<warp::reply::Response, Infallible> {
    let _guard = state.map_store_lock.lock().await;
    match download_map_view(&state.map_store, request).await {
        Ok(response) => Ok(json_map_download_response(response)),
        Err(error) => {
            let message = error.to_string();
            let status = if message.contains("no map tiles could be downloaded") {
                warp::http::StatusCode::BAD_GATEWAY
            } else {
                warp::http::StatusCode::BAD_REQUEST
            };
            Ok(json_error_response(status, &message))
        }
    }
}

pub async fn handle_delete_map_view(
    view_id: String,
    state: AppState,
) -> Result<warp::reply::Response, Infallible> {
    let _guard = state.map_store_lock.lock().await;
    match delete_map_view(&state.map_store, &view_id).await {
        Ok(response) => Ok(json_map_delete_response(response)),
        Err(error) => {
            let message = error.to_string();
            let status = if message.contains("not found") {
                warp::http::StatusCode::NOT_FOUND
            } else {
                warp::http::StatusCode::INTERNAL_SERVER_ERROR
            };
            Ok(json_error_response(status, &message))
        }
    }
}

pub async fn handle_plan_map_view(
    request: MapDownloadRequest,
    state: AppState,
) -> Result<warp::reply::Response, Infallible> {
    match plan_map_view(&state.map_store, request).await {
        Ok(response) => Ok(json_map_plan_response(response)),
        Err(error) => Ok(json_error_response(
            warp::http::StatusCode::BAD_REQUEST,
            &error.to_string(),
        )),
    }
}

pub async fn handle_commit_map_view(
    request: MapCommitRequest,
    state: AppState,
) -> Result<warp::reply::Response, Infallible> {
    let _guard = state.map_store_lock.lock().await;
    match commit_map_view(&state.map_store, request.view).await {
        Ok(response) => Ok(json_map_commit_response(response)),
        Err(error) => Ok(json_error_response(
            warp::http::StatusCode::BAD_REQUEST,
            &error.to_string(),
        )),
    }
}

pub async fn handle_map_tile(
    z: u8,
    x: u32,
    y: u32,
    query: MapTileQuery,
    state: AppState,
) -> Result<warp::reply::Response, Infallible> {
    if !valid_tile_coord(z, x, y) {
        return Ok(
            warp::reply::with_status("tile not found", warp::http::StatusCode::NOT_FOUND)
                .into_response(),
        );
    }

    let source = match selected_map_tile_source(query.source.as_deref()) {
        Ok(source) => source,
        Err(error) => {
            return Ok(json_error_response(
                warp::http::StatusCode::BAD_REQUEST,
                &error.to_string(),
            ));
        }
    };
    let tile = TileCoord { z, x, y };

    match read_cached_map_tile(&state.map_store, source, tile).await {
        Ok(Some(data)) => {
            let content_type = map_tile_content_type(&data).unwrap_or("application/octet-stream");
            Ok(warp::http::Response::builder()
                .status(warp::http::StatusCode::OK)
                .header("content-type", content_type)
                .header("cache-control", "no-store")
                .body(warp::hyper::Body::from(data))
                .unwrap_or_else(|_| {
                    warp::reply::with_status(
                        "tile response error",
                        warp::http::StatusCode::INTERNAL_SERVER_ERROR,
                    )
                    .into_response()
                }))
        }
        Ok(None) => Ok(warp::reply::with_status(
            "tile not found",
            warp::http::StatusCode::NOT_FOUND,
        )
        .into_response()),
        Err(error) => Ok(json_error_response(
            warp::http::StatusCode::INTERNAL_SERVER_ERROR,
            &error.to_string(),
        )),
    }
}

pub async fn handle_upload_map_tile(
    z: u8,
    x: u32,
    y: u32,
    query: MapTileQuery,
    data: warp::hyper::body::Bytes,
    state: AppState,
) -> Result<warp::reply::Response, Infallible> {
    if !valid_tile_coord(z, x, y) {
        return Ok(
            warp::reply::with_status("tile not found", warp::http::StatusCode::NOT_FOUND)
                .into_response(),
        );
    }
    if data.is_empty() {
        return Ok(json_error_response(
            warp::http::StatusCode::BAD_REQUEST,
            "tile upload cannot be empty",
        ));
    }

    let tile = TileCoord { z, x, y };
    let source = match selected_map_tile_source(query.source.as_deref()) {
        Ok(source) => source,
        Err(error) => {
            warn!("rejected uploaded map tile z={z} x={x} y={y}: {error}");
            return Ok(json_error_response(
                warp::http::StatusCode::BAD_REQUEST,
                &error.to_string(),
            ));
        }
    };
    match write_map_tile_bytes(&state.map_store, source, tile, data.as_ref()).await {
        Ok(()) => Ok(json_map_tile_upload_response(MapTileUploadResponse {
            ok: true,
            z,
            x,
            y,
            size_bytes: data.len(),
        })),
        Err(error) => {
            let message = error.to_string();
            warn!(
                "rejected uploaded map tile source={} z={} x={} y={} size={} bytes: {}",
                source.id,
                z,
                x,
                y,
                data.len(),
                message
            );
            let status = if message.starts_with("tile data ")
                || message.starts_with("tile PNG ")
                || message.starts_with("tile JPEG ")
                || message.starts_with("tile image ")
            {
                warp::http::StatusCode::BAD_REQUEST
            } else {
                warp::http::StatusCode::INTERNAL_SERVER_ERROR
            };
            Ok(json_error_response(status, &message))
        }
    }
}

fn json_map_views_response(body: MapViewsResponse) -> warp::reply::Response {
    warp::reply::with_status(warp::reply::json(&body), warp::http::StatusCode::OK).into_response()
}

fn json_map_debug_response(body: MapDebugResponse) -> warp::reply::Response {
    warp::reply::with_status(warp::reply::json(&body), warp::http::StatusCode::OK).into_response()
}

fn json_map_download_response(body: MapDownloadResponse) -> warp::reply::Response {
    warp::reply::with_status(warp::reply::json(&body), warp::http::StatusCode::OK).into_response()
}

fn json_map_plan_response(body: MapDownloadPlanResponse) -> warp::reply::Response {
    warp::reply::with_status(warp::reply::json(&body), warp::http::StatusCode::OK).into_response()
}

fn json_map_commit_response(body: MapCommitResponse) -> warp::reply::Response {
    warp::reply::with_status(warp::reply::json(&body), warp::http::StatusCode::OK).into_response()
}

fn json_map_delete_response(body: MapDeleteResponse) -> warp::reply::Response {
    warp::reply::with_status(warp::reply::json(&body), warp::http::StatusCode::OK).into_response()
}

fn json_map_tile_upload_response(body: MapTileUploadResponse) -> warp::reply::Response {
    warp::reply::with_status(warp::reply::json(&body), warp::http::StatusCode::OK).into_response()
}
