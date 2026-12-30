//! A bundle's assets and the check that a cached bundle is still whole.

use super::bundle::{
    PaperMetadata, ASSET_MANIFEST_SCHEMA_VERSION, EMPTY_ASSET_MANIFEST, KNOWN_CONVERTERS,
};
use crate::util::{err, sha256_hex};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Component, Path};

#[derive(Deserialize)]
pub(super) struct AssetManifest {
    pub(super) schema_version: u32,
    pub(super) assets: Vec<AssetManifestEntry>,
}

#[derive(Deserialize, Serialize)]
pub(super) struct AssetManifestEntry {
    pub(super) path: String,
    pub(super) sha256: String,
    pub(super) size: u64,
    #[serde(rename = "type")]
    pub(super) mime_type: String,
    /// Where a webpage's picture was downloaded from.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub(super) source: Option<String>,
}

/// An empty `paper_assets/`, replacing whatever a converter left there: text
/// without extractable figures still owes the bundle its manifest.
pub(super) fn reset_asset_manifest(dir: &Path) -> Result<(), String> {
    let assets_dir = dir.join("paper_assets");
    if assets_dir.exists() {
        fs::remove_dir_all(&assets_dir).map_err(err)?;
    }
    fs::create_dir_all(&assets_dir).map_err(err)?;
    fs::write(assets_dir.join("manifest.json"), EMPTY_ASSET_MANIFEST).map_err(err)
}

pub(super) fn read_asset_manifest(dir: &Path) -> Result<AssetManifest, String> {
    let bytes = fs::read(dir.join("paper_assets/manifest.json")).map_err(err)?;
    serde_json::from_slice(&bytes).map_err(|error| format!("Invalid paper asset manifest: {error}"))
}

/// A manifest path that stays inside the bundle's `paper_assets/`.
pub(super) fn is_bundle_asset_path(path: &Path) -> bool {
    path.starts_with("paper_assets")
        && path.components().all(|component| matches!(component, Component::Normal(_)))
}

pub(super) fn validate_paper_bundle(
    directory: &Path, metadata: &PaperMetadata,
) -> Result<(), String> {
    if !KNOWN_CONVERTERS.contains(&metadata.converter.as_str())
        || metadata.asset_manifest_schema_version != ASSET_MANIFEST_SCHEMA_VERSION
    {
        return Err("The cached paper was produced by an unsupported converter.".to_string());
    }
    let paper = fs::read(directory.join("paper.md")).map_err(err)?;
    if sha256_hex(&paper) != metadata.paper_sha256 {
        return Err("The cached paper markdown does not match its metadata.".to_string());
    }
    let manifest = read_asset_manifest(directory)?;
    if manifest.schema_version != ASSET_MANIFEST_SCHEMA_VERSION {
        return Err("Unsupported paper asset manifest version.".to_string());
    }
    let canonical_directory = fs::canonicalize(directory).map_err(err)?;
    for asset in manifest.assets {
        let relative = Path::new(&asset.path);
        if !is_bundle_asset_path(relative) {
            return Err(format!("Unsafe paper asset path: {}", asset.path));
        }
        if !matches!(
            asset.mime_type.as_str(),
            "image/png" | "image/jpeg" | "image/gif" | "image/webp" | "image/svg+xml"
        ) {
            return Err(format!("Unsupported paper asset type: {}", asset.mime_type));
        }
        let canonical_path = fs::canonicalize(directory.join(relative))
            .map_err(|_| format!("Paper asset is missing: {}", asset.path))?;
        if !canonical_path.starts_with(&canonical_directory) || !canonical_path.is_file() {
            return Err(format!("Unsafe paper asset path: {}", asset.path));
        }
        let bytes = fs::read(&canonical_path).map_err(err)?;
        if bytes.len() as u64 != asset.size || sha256_hex(&bytes) != asset.sha256 {
            return Err(format!("Paper asset failed integrity validation: {}", asset.path));
        }
    }
    Ok(())
}
