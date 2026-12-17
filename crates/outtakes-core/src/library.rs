use std::collections::HashSet;
use std::io;

use serde::{Deserialize, Serialize};

const CLIP_SCHEMA_VERSION: i32 = 1;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct VersionInfo {
    pub file: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub kind: String,
    #[serde(default)]
    pub duration: f64,
    #[serde(default)]
    pub width: i32,
    #[serde(default)]
    pub height: i32,
    #[serde(default)]
    pub tracks: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct ShareRecord {
    #[serde(default)]
    pub preset: String,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub url: String,
    #[serde(default)]
    pub status: String,
    #[serde(default)]
    pub error: String,
    #[serde(default)]
    pub source_file: String,
    #[serde(default)]
    pub source_size: i64,
    #[serde(default)]
    pub source_mtime: i64,
    #[serde(default)]
    pub uploaded_at: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ClipMeta {
    #[serde(default)]
    pub schema_version: i32,
    #[serde(default)]
    pub id: String,
    #[serde(default)]
    pub created_at: String,
    #[serde(default)]
    pub active_file: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub game: String,
    #[serde(default)]
    pub tags: Vec<String>,
    #[serde(default)]
    pub duration: f64,
    #[serde(default)]
    pub width: i32,
    #[serde(default)]
    pub height: i32,
    #[serde(default)]
    pub tracks: Vec<String>,
    #[serde(default)]
    pub versions: Vec<VersionInfo>,
    #[serde(default)]
    pub shares: std::collections::BTreeMap<String, ShareRecord>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct ClipView {
    #[serde(flatten)]
    pub meta: ClipMeta,
    #[serde(default)]
    pub active_path: String,
    #[serde(default)]
    pub thumb_path: String,
}

impl ClipMeta {
    pub fn normalize(&mut self) {
        self.title = self.title.trim().to_string();
        self.game = self.game.trim().to_string();
        self.tags = normalize_tags(&self.tags);
    }

    pub fn active_version(&self) -> Option<&VersionInfo> {
        self.versions.iter().find(|v| v.file == self.active_file)
    }
}

impl ClipView {
    pub fn active_version(&self) -> Option<&VersionInfo> {
        self.meta.active_version()
    }
}

pub fn normalize_tags(tags: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for raw in tags {
        let tag = raw.trim().to_string();
        if tag.is_empty() {
            continue;
        }
        if seen.insert(tag.to_lowercase()) {
            out.push(tag);
        }
    }
    out
}

/// Turns arbitrary text into a filename-safe token.
pub fn slugify(text: &str) -> String {
    let text = text.trim();
    if text.is_empty() {
        return String::new();
    }
    let re = regex::Regex::new(r"[^A-Za-z0-9]+").expect("valid slug regex");
    let mut out = re.replace_all(text, "-").into_owned();
    out = out.trim_matches('-').to_string();
    if out.len() > 48 {
        out.truncate(48);
        out = out.trim_matches('-').to_string();
    }
    out
}

/// Builds Outtakes_YYYY-MM-DD_HH-MM-SS[_Game] and makes it unique in dir.
pub fn new_clip_stem(
    dir: &std::path::Path,
    now: chrono::DateTime<chrono::Local>,
    game: &str,
) -> String {
    let mut base = format!("Outtakes_{}", now.format("%Y-%m-%d_%H-%M-%S"));
    let slug = slugify(game);
    if !slug.is_empty() {
        base.push('_');
        base.push_str(&slug);
    }
    unique_stem(dir, &base)
}

fn unique_stem(dir: &std::path::Path, base: &str) -> String {
    let mut stem = base.to_string();
    let mut n = 2;
    loop {
        let mp4 = dir.join(format!("{stem}.mp4"));
        let json = dir.join(format!("{stem}.json"));
        if !mp4.exists() && !json.exists() {
            return stem;
        }
        stem = format!("{base}_{n}");
        n += 1;
    }
}

pub fn sidecar_path(clips_dir: &std::path::Path, id: &str) -> std::path::PathBuf {
    clips_dir.join(format!("{id}.json"))
}

pub fn active_path(clips_dir: &std::path::Path, meta: &ClipMeta) -> std::path::PathBuf {
    clips_dir.join(&meta.active_file)
}

pub fn shares_dir(clips_dir: &std::path::Path, id: &str) -> std::path::PathBuf {
    clips_dir.join("shares").join(id)
}

pub fn share_copy_path(clips_dir: &std::path::Path, id: &str, preset: &str) -> std::path::PathBuf {
    shares_dir(clips_dir, id).join(format!("{preset}.mp4"))
}

pub fn thumb_path(cache_dir: &std::path::Path, active_file: &str) -> std::path::PathBuf {
    use sha1::{Digest, Sha1};
    let mut hasher = Sha1::new();
    hasher.update(active_file.as_bytes());
    let sum = hasher.finalize();
    let name = std::path::Path::new(active_file)
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let hash = hex::encode(&sum[..4]);
    cache_dir.join("thumbs").join(format!("{name}_{hash}.jpg"))
}

/// Writes a sidecar atomically.
pub fn write_meta(clips_dir: &std::path::Path, mut meta: ClipMeta) -> Result<(), String> {
    meta.normalize();
    if meta.id.is_empty() {
        return Err("clip id is required".to_string());
    }
    if meta.active_file.is_empty() {
        return Err("active file is required".to_string());
    }
    if meta.schema_version == 0 {
        meta.schema_version = CLIP_SCHEMA_VERSION;
    }
    std::fs::create_dir_all(clips_dir).map_err(|e| e.to_string())?;
    let data = serde_json::to_vec_pretty(&meta).map_err(|e| e.to_string())?;
    let path = sidecar_path(clips_dir, &meta.id);
    let tmp = path.with_extension("json.tmp");
    let mut bytes = data;
    bytes.push(b'\n');
    std::fs::write(&tmp, bytes).map_err(|e| e.to_string())?;
    std::fs::rename(&tmp, &path).map_err(|e| e.to_string())
}

pub fn read_meta(path: &std::path::Path) -> Result<ClipMeta, String> {
    let data = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let mut meta: ClipMeta = serde_json::from_str(&data).map_err(|e| e.to_string())?;
    meta.normalize();
    if meta.id.is_empty() {
        return Err(format!(
            "sidecar {} has no id",
            path.file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default()
        ));
    }
    Ok(meta)
}

pub fn load_clip(clips_dir: &std::path::Path, id: &str) -> Result<ClipMeta, String> {
    let meta = read_meta(&sidecar_path(clips_dir, id))?;
    if !active_path(clips_dir, &meta).exists() {
        return Err(format!("active clip file {} is missing", meta.active_file));
    }
    Ok(meta)
}

/// Scans top-level sidecars, ignoring hidden dirs and shares.
pub fn list_clips(clips_dir: &std::path::Path) -> Result<Vec<ClipMeta>, String> {
    let entries = match std::fs::read_dir(clips_dir) {
        Ok(entries) => entries,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(err.to_string()),
    };
    let mut clips = Vec::new();
    for entry in entries.flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') || !name.ends_with(".json") {
            continue;
        }
        if entry.path().is_dir() {
            continue;
        }
        let Ok(meta) = read_meta(&entry.path()) else {
            continue;
        };
        if !active_path(clips_dir, &meta).exists() {
            continue;
        }
        clips.push(meta);
    }
    clips.sort_by(|a, b| b.created_at.cmp(&a.created_at));
    Ok(clips)
}

pub fn clip_view_for(
    clips_dir: &std::path::Path,
    cache_dir: &std::path::Path,
    meta: ClipMeta,
) -> ClipView {
    let active = active_path(clips_dir, &meta);
    let mut view_meta = meta;
    for rec in view_meta.shares.values_mut() {
        if !rec.path.is_empty() && !std::path::Path::new(&rec.path).is_absolute() {
            rec.path = clips_dir.join(&rec.path).to_string_lossy().into_owned();
        }
    }
    let thumb = thumb_path(cache_dir, &view_meta.active_file);
    let thumb_path = if thumb.exists() {
        thumb.to_string_lossy().into_owned()
    } else {
        String::new()
    };
    ClipView {
        meta: view_meta,
        active_path: active.to_string_lossy().into_owned(),
        thumb_path,
    }
}

pub fn list_clip_views(
    clips_dir: &std::path::Path,
    cache_dir: &std::path::Path,
) -> Result<Vec<ClipView>, String> {
    Ok(list_clips(clips_dir)?
        .into_iter()
        .map(|meta| clip_view_for(clips_dir, cache_dir, meta))
        .collect())
}

/// Next _vN.mp4 filename for a derived version.
pub fn next_version_file(clips_dir: &std::path::Path, id: &str) -> String {
    let mut n = 2;
    loop {
        let name = format!("{id}_v{n}.mp4");
        if !clips_dir.join(&name).exists() {
            return name;
        }
        n += 1;
    }
}

pub fn add_version(
    clips_dir: &std::path::Path,
    meta: &mut ClipMeta,
    file: &str,
    kind: &str,
    now: chrono::DateTime<chrono::Utc>,
    info: &crate::media::MediaInfo,
) -> Result<(), String> {
    meta.versions.push(VersionInfo {
        file: file.to_string(),
        created_at: now.format("%Y-%m-%dT%H:%M:%SZ").to_string(),
        kind: kind.to_string(),
        duration: info.duration,
        width: info.width,
        height: info.height,
        tracks: info.tracks.clone(),
    });
    meta.active_file = file.to_string();
    meta.duration = info.duration;
    meta.width = info.width;
    meta.height = info.height;
    meta.tracks = info.tracks.clone();
    write_meta(clips_dir, meta.clone())
}

pub fn restore_version(
    clips_dir: &std::path::Path,
    meta: &mut ClipMeta,
    file: &str,
) -> Result<(), String> {
    let found = meta
        .versions
        .iter()
        .find(|v| v.file == file)
        .cloned()
        .ok_or_else(|| format!("version {file:?} not found"))?;
    if !clips_dir.join(&found.file).exists() {
        return Err(format!("version file {} is missing", found.file));
    }
    meta.active_file = found.file;
    meta.duration = found.duration;
    meta.width = found.width;
    meta.height = found.height;
    meta.tracks = found.tracks;
    write_meta(clips_dir, meta.clone())
}

pub fn update_meta(clips_dir: &std::path::Path, meta: &ClipMeta) -> Result<(), String> {
    write_meta(clips_dir, meta.clone())
}

pub fn delete_clip_chain(
    clips_dir: &std::path::Path,
    cache_dir: &std::path::Path,
    id: &str,
) -> Result<(), String> {
    if let Ok(meta) = read_meta(&sidecar_path(clips_dir, id)) {
        for v in &meta.versions {
            let _ = std::fs::remove_file(clips_dir.join(&v.file));
            let _ = std::fs::remove_file(thumb_path(cache_dir, &v.file));
        }
        let _ = std::fs::remove_file(thumb_path(cache_dir, &meta.active_file));
    }
    let _ = std::fs::remove_dir_all(shares_dir(clips_dir, id));
    match std::fs::remove_file(sidecar_path(clips_dir, id)) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err.to_string()),
    }
}

pub fn current_source_signature(
    clips_dir: &std::path::Path,
    meta: &ClipMeta,
) -> Result<(i64, i64), String> {
    let info = std::fs::metadata(active_path(clips_dir, meta)).map_err(|e| e.to_string())?;
    let mtime = info
        .modified()
        .ok()
        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|d| d.as_nanos() as i64)
        .unwrap_or(0);
    Ok((info.len() as i64, mtime))
}

pub fn has_current_share(clips_dir: &std::path::Path, meta: &ClipMeta, rec: &ShareRecord) -> bool {
    if rec.status != "done" || rec.path.is_empty() || rec.source_file != meta.active_file {
        return false;
    }
    let Ok((size, mtime)) = current_source_signature(clips_dir, meta) else {
        return false;
    };
    if rec.source_size != size || rec.source_mtime != mtime {
        return false;
    }
    clips_dir.join(&rec.path).exists()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clip_view_json_has_one_shares_field_and_roundtrips() {
        let mut meta = ClipMeta {
            schema_version: 1,
            id: "Outtakes_test".to_string(),
            created_at: "2026-12-17T01:00:00Z".to_string(),
            active_file: "Outtakes_test.mp4".to_string(),
            title: "Test".to_string(),
            game: String::new(),
            tags: vec![],
            duration: 2.0,
            width: 320,
            height: 180,
            tracks: vec!["Mix".to_string()],
            versions: vec![],
            shares: Default::default(),
        };
        meta.shares.insert(
            "good".to_string(),
            ShareRecord {
                preset: "good".to_string(),
                status: "done".to_string(),
                url: "https://example.com/x.mp4".to_string(),
                ..Default::default()
            },
        );
        let view = ClipView {
            meta,
            active_path: "/tmp/Outtakes_test.mp4".to_string(),
            thumb_path: String::new(),
        };
        let raw = serde_json::to_string(&view).unwrap();
        assert_eq!(raw.matches("\"shares\"").count(), 1, "{raw}");
        let parsed: ClipView = serde_json::from_str(&raw).unwrap();
        assert_eq!(parsed.meta.shares["good"].status, "done");
    }
}
