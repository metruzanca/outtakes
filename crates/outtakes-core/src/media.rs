use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde::{Deserialize, Serialize};

use crate::host::Host;

/// Subset of ffprobe output Outtakes needs.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct MediaInfo {
    pub duration: f64,
    pub width: i32,
    pub height: i32,
    pub audio_streams: i32,
    pub tracks: Vec<String>,
}

#[derive(Deserialize)]
struct FfprobeOutput {
    #[serde(default)]
    format: FfprobeFormat,
    #[serde(default)]
    streams: Vec<FfprobeStream>,
}

#[derive(Deserialize, Default)]
struct FfprobeFormat {
    #[serde(default)]
    duration: String,
}

#[derive(Deserialize)]
struct FfprobeStream {
    #[serde(default)]
    codec_type: String,
    #[serde(default)]
    width: i32,
    #[serde(default)]
    height: i32,
    #[serde(default)]
    duration: String,
    #[serde(default)]
    tags: BTreeMap<String, String>,
}

pub fn summarize_stderr(raw: &str) -> String {
    let raw = raw.trim();
    if raw.len() > 1200 {
        raw[raw.len() - 1200..].to_string()
    } else {
        raw.to_string()
    }
}

pub async fn probe_media(host: &dyn Host, path: &Path) -> Result<MediaInfo, String> {
    let args = vec![
        "-v".to_string(),
        "error".to_string(),
        "-print_format".to_string(),
        "json".to_string(),
        "-show_format".to_string(),
        "-show_streams".to_string(),
        path.to_string_lossy().into_owned(),
    ];
    let output = host
        .command("ffprobe", &args, false)
        .output()
        .await
        .map_err(|e| {
            format!(
                "ffprobe {}: {e}: {}",
                path.file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default(),
                String::new()
            )
        })?;
    if !output.status.success() {
        return Err(format!(
            "ffprobe {}: {}: {}",
            path.file_name()
                .map(|s| s.to_string_lossy().into_owned())
                .unwrap_or_default(),
            output.status,
            summarize_stderr(&String::from_utf8_lossy(&output.stderr))
        ));
    }
    let raw: FfprobeOutput = serde_json::from_slice(&output.stdout)
        .map_err(|e| format!("decode ffprobe output: {e}"))?;
    let mut info = MediaInfo::default();
    if let Ok(d) = raw.format.duration.parse::<f64>() {
        info.duration = d;
    }
    let mut audio_n = 0;
    for stream in raw.streams {
        if info.duration == 0.0 {
            if let Ok(d) = stream.duration.parse::<f64>() {
                info.duration = d;
            }
        }
        match stream.codec_type.as_str() {
            "video" => {
                if info.width == 0 {
                    info.width = stream.width;
                    info.height = stream.height;
                }
            }
            "audio" => {
                audio_n += 1;
                let mut title = stream
                    .tags
                    .get("title")
                    .cloned()
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                if title.is_empty() {
                    let handler = stream
                        .tags
                        .get("handler_name")
                        .cloned()
                        .unwrap_or_default()
                        .trim()
                        .to_string();
                    if !handler.is_empty() && handler != "SoundHandler" {
                        title = handler;
                    }
                }
                if title.is_empty() {
                    title = stream
                        .tags
                        .get("name")
                        .cloned()
                        .unwrap_or_default()
                        .trim()
                        .to_string();
                }
                if title.is_empty() {
                    title = format!("Audio {audio_n}");
                }
                info.tracks.push(title);
            }
            _ => {}
        }
    }
    info.audio_streams = audio_n;
    Ok(info)
}

async fn run_ffmpeg(host: &dyn Host, args: &[String]) -> Result<(), String> {
    let output = host
        .command("ffmpeg", args, false)
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .await
        .map_err(|e| format!("ffmpeg: {e}"))?;
    if output.status.success() {
        return Ok(());
    }
    Err(format!(
        "ffmpeg: {}: {}",
        output.status,
        summarize_stderr(&String::from_utf8_lossy(&output.stderr))
    ))
}

fn audio_title_args(index: usize, title: &str) -> Vec<String> {
    vec![
        format!("-metadata:s:a:{index}"),
        format!("title={title}"),
        format!("-metadata:s:a:{index}"),
        format!("handler_name={title}"),
    ]
}

async fn run_ffmpeg_encoder_fallback<F>(host: &dyn Host, build: F) -> Result<(), String>
where
    F: Fn(bool) -> Vec<String>,
{
    match run_ffmpeg(host, &build(true)).await {
        Ok(()) => Ok(()),
        Err(err) => match run_ffmpeg(host, &build(false)).await {
            Ok(()) => Ok(()),
            Err(retry_err) => Err(format!("{err}; fallback also failed: {retry_err}")),
        },
    }
}

/// Waits until size and mtime stop changing and ffprobe reports a positive duration.
pub async fn wait_for_finalized_file(
    host: &dyn Host,
    path: &Path,
    max_wait: Duration,
    inactivity: Duration,
) -> Result<MediaInfo, String> {
    let max_wait = if max_wait.is_zero() {
        Duration::from_secs(600)
    } else {
        max_wait
    };
    let inactivity = if inactivity.is_zero() {
        Duration::from_secs(15)
    } else {
        inactivity
    };
    let deadline = tokio::time::Instant::now() + max_wait;
    let mut last_size: i64 = -1;
    let mut last_mtime: i64 = 0;
    let mut last_change = tokio::time::Instant::now();
    let mut stable = 0;
    while tokio::time::Instant::now() < deadline {
        if let Ok(st) = tokio::fs::metadata(path).await {
            let size = st.len() as i64;
            if size > 0 {
                let mtime = st
                    .modified()
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .map(|d| d.as_nanos() as i64)
                    .unwrap_or(0);
                if size != last_size || mtime != last_mtime {
                    last_size = size;
                    last_mtime = mtime;
                    last_change = tokio::time::Instant::now();
                    stable = 0;
                } else {
                    stable += 1;
                }
                if stable >= 3 {
                    if let Ok(info) = probe_media(host, path).await {
                        if info.duration > 0.0 {
                            return Ok(info);
                        }
                    }
                    stable = 0;
                }
            }
        }
        if tokio::time::Instant::now().duration_since(last_change) > inactivity && last_size > 0 {
            return Err(format!(
                "file stopped growing but ffprobe cannot read it: {}",
                path.file_name()
                    .map(|s| s.to_string_lossy().into_owned())
                    .unwrap_or_default()
            ));
        }
        tokio::time::sleep(Duration::from_millis(250)).await;
    }
    Err(format!(
        "timed out waiting for {}",
        path.file_name()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default()
    ))
}

/// Finalizes a GSR raw replay file: last trim_seconds cut when shorter, derived
/// Mix track first, source tracks after with names preserved.
pub async fn finalize_clip(
    host: &dyn Host,
    src: &Path,
    dst: &Path,
    source_names: &[String],
    trim_seconds: f64,
) -> Result<MediaInfo, String> {
    let src_info = probe_media(host, src).await?;
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = PathBuf::from(format!("{}.tmp.mp4", dst.to_string_lossy()));
    let result = finalize_clip_inner(host, src, &tmp, &src_info, source_names, trim_seconds).await;
    if let Err(err) = result {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    std::fs::rename(&tmp, dst).map_err(|e| e.to_string())?;
    let mut info = probe_media(host, dst).await?;
    if info.tracks.is_empty() && !source_names.is_empty() {
        let mut expected = vec!["Mix".to_string()];
        expected.extend(source_names.iter().cloned());
        info.tracks = expected;
    }
    Ok(info)
}

async fn finalize_clip_inner(
    host: &dyn Host,
    src: &Path,
    tmp: &Path,
    src_info: &MediaInfo,
    source_names: &[String],
    trim_seconds: f64,
) -> Result<(), String> {
    let trim = trim_seconds > 0.0 && src_info.duration > trim_seconds + 0.25;
    let start = if trim {
        (src_info.duration - trim_seconds).max(0.0)
    } else {
        0.0
    };
    let n = src_info.audio_streams as usize;
    let mut names = Vec::with_capacity(n);
    for i in 0..n {
        let name = if i < source_names.len() && !source_names[i].is_empty() {
            source_names[i].clone()
        } else if i < src_info.tracks.len() && !src_info.tracks[i].is_empty() {
            src_info.tracks[i].clone()
        } else {
            format!("Source {}", i + 1)
        };
        names.push(name);
    }
    let mix_filter = if n > 0 {
        let mut filter = String::new();
        for i in 0..n {
            filter.push_str(&format!(
                "[0:a:{i}]aformat=sample_fmts=fltp:sample_rates=48000:channel_layouts=stereo[a{i}];"
            ));
        }
        for i in 0..n {
            filter.push_str(&format!("[a{i}]"));
        }
        filter.push_str(&format!(
            "amix=inputs={n}:normalize=1:dropout_transition=0[mix]"
        ));
        Some(filter)
    } else {
        None
    };

    let src_s = src.to_string_lossy().into_owned();
    let tmp_s = tmp.to_string_lossy().into_owned();

    if trim {
        let build = |nvenc: bool| {
            let mut args = vec![
                "-hide_banner".to_string(),
                "-loglevel".to_string(),
                "error".to_string(),
                "-ss".to_string(),
                format!("{start:.3}"),
                "-i".to_string(),
                src_s.clone(),
                "-t".to_string(),
                format!("{trim_seconds:.3}"),
            ];
            if let Some(filter) = &mix_filter {
                args.push("-filter_complex".to_string());
                args.push(filter.clone());
                args.push("-map".to_string());
                args.push("0:v:0?".to_string());
                args.push("-map".to_string());
                args.push("[mix]".to_string());
                args.push("-map".to_string());
                args.push("0:a?".to_string());
                args.push("-c:a:0".to_string());
                args.push("aac".to_string());
                args.push("-b:a:0".to_string());
                args.push("192k".to_string());
                args.extend(audio_title_args(0, "Mix"));
                for i in 1..=n {
                    args.push(format!("-c:a:{i}"));
                    args.push("aac".to_string());
                    args.push(format!("-b:a:{i}"));
                    args.push("192k".to_string());
                    args.extend(audio_title_args(i, &names[i - 1]));
                }
            } else {
                args.extend([
                    "-map".to_string(),
                    "0:v:0?".to_string(),
                    "-map".to_string(),
                    "0:a?".to_string(),
                ]);
            }
            if nvenc {
                args.extend(
                    [
                        "-c:v",
                        "h264_nvenc",
                        "-preset",
                        "p5",
                        "-rc",
                        "vbr",
                        "-cq",
                        "18",
                        "-b:v",
                        "0",
                    ]
                    .map(String::from),
                );
            } else {
                args.extend(
                    ["-c:v", "libx264", "-preset", "veryfast", "-crf", "18"].map(String::from),
                );
            }
            args.extend(["-pix_fmt", "yuv420p", "-movflags", "+faststart", "-y"].map(String::from));
            args.push(tmp_s.clone());
            args
        };
        run_ffmpeg_encoder_fallback(host, build).await
    } else if n == 0 {
        run_ffmpeg(
            host,
            &[
                "-hide_banner",
                "-loglevel",
                "error",
                "-i",
                &src_s,
                "-map",
                "0:v:0?",
                "-map",
                "0:a?",
                "-c",
                "copy",
                "-movflags",
                "+faststart",
                "-y",
                &tmp_s,
            ]
            .map(String::from),
        )
        .await
    } else {
        let mut args = vec![
            "-hide_banner".to_string(),
            "-loglevel".to_string(),
            "error".to_string(),
            "-i".to_string(),
            src_s,
            "-filter_complex".to_string(),
            mix_filter.unwrap_or_default(),
            "-map".to_string(),
            "0:v:0?".to_string(),
            "-map".to_string(),
            "[mix]".to_string(),
            "-map".to_string(),
            "0:a?".to_string(),
            "-c:v".to_string(),
            "copy".to_string(),
            "-c:a:0".to_string(),
            "aac".to_string(),
            "-b:a:0".to_string(),
            "192k".to_string(),
        ];
        args.extend(audio_title_args(0, "Mix"));
        for i in 1..=n {
            args.push(format!("-c:a:{i}"));
            args.push("copy".to_string());
            args.extend(audio_title_args(i, &names[i - 1]));
        }
        args.extend(["-movflags", "+faststart", "-y"].map(String::from));
        args.push(tmp_s);
        run_ffmpeg(host, &args).await
    }
}

/// Re-encodes the active clip to an exact range, preserving every audio track.
pub async fn trim_exact(
    host: &dyn Host,
    src: &Path,
    dst: &Path,
    start: f64,
    end: f64,
    info: &MediaInfo,
) -> Result<MediaInfo, String> {
    let start = start.max(0.0);
    if end <= start {
        return Err("trim end must be greater than start".to_string());
    }
    let duration = end - start;
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = PathBuf::from(format!("{}.trim.mp4", dst.to_string_lossy()));
    let src_s = src.to_string_lossy().into_owned();
    let tmp_s = tmp.to_string_lossy().into_owned();
    let build = |nvenc: bool| {
        let mut args = vec![
            "-hide_banner".to_string(),
            "-loglevel".to_string(),
            "error".to_string(),
            "-ss".to_string(),
            format!("{start:.3}"),
            "-i".to_string(),
            src_s.clone(),
            "-t".to_string(),
            format!("{duration:.3}"),
            "-map".to_string(),
            "0:v:0?".to_string(),
            "-map".to_string(),
            "0:a?".to_string(),
        ];
        if nvenc {
            args.extend(
                [
                    "-c:v",
                    "h264_nvenc",
                    "-preset",
                    "p5",
                    "-rc",
                    "vbr",
                    "-cq",
                    "19",
                    "-b:v",
                    "0",
                ]
                .map(String::from),
            );
        } else {
            args.extend(["-c:v", "libx264", "-preset", "veryfast", "-crf", "18"].map(String::from));
        }
        args.extend(["-pix_fmt", "yuv420p", "-c:a", "aac", "-b:a", "192k"].map(String::from));
        for (i, title) in info.tracks.iter().enumerate() {
            args.extend(audio_title_args(i, title));
        }
        args.extend(["-movflags", "+faststart", "-y"].map(String::from));
        args.push(tmp_s.clone());
        args
    };
    let result = run_ffmpeg_encoder_fallback(host, build).await;
    if let Err(err) = result {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    std::fs::rename(&tmp, dst).map_err(|e| e.to_string())?;
    let mut out = probe_media(host, dst).await?;
    if out.tracks.is_empty() {
        out.tracks = info.tracks.clone();
    }
    Ok(out)
}

#[derive(Clone, Copy, Debug)]
pub struct SharePreset {
    pub id: &'static str,
    pub label: &'static str,
    pub max_w: i32,
    pub bitrate: i32,
}

pub const SHARE_PRESETS: &[SharePreset] = &[
    SharePreset {
        id: "good",
        label: "Good (1080p, ~8 Mbps)",
        max_w: 1920,
        bitrate: 8_000_000,
    },
    SharePreset {
        id: "small",
        label: "Small (720p, ~4 Mbps)",
        max_w: 1280,
        bitrate: 4_000_000,
    },
    SharePreset {
        id: "original",
        label: "Original copy",
        max_w: 0,
        bitrate: 0,
    },
];

pub fn valid_share_preset(preset: &str) -> bool {
    SHARE_PRESETS.iter().any(|p| p.id == preset)
}

pub async fn encode_share(
    host: &dyn Host,
    src: &Path,
    dst: &Path,
    preset: &str,
) -> Result<(), String> {
    let spec = SHARE_PRESETS
        .iter()
        .find(|p| p.id == preset)
        .ok_or_else(|| format!("unknown share preset {preset:?}"))?;
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = PathBuf::from(format!("{}.share.mp4", dst.to_string_lossy()));
    let src_s = src.to_string_lossy().into_owned();
    let tmp_s = tmp.to_string_lossy().into_owned();
    if preset == "original" {
        let args = vec![
            "-hide_banner".to_string(),
            "-loglevel".to_string(),
            "error".to_string(),
            "-i".to_string(),
            src_s,
            "-map".to_string(),
            "0:v:0?".to_string(),
            "-map".to_string(),
            "0:a:0?".to_string(),
            "-c".to_string(),
            "copy".to_string(),
            "-movflags".to_string(),
            "+faststart".to_string(),
            "-y".to_string(),
            tmp_s,
        ];
        let result = run_ffmpeg(host, &args).await;
        if let Err(err) = result {
            let _ = std::fs::remove_file(&tmp);
            return Err(err);
        }
        return std::fs::rename(&tmp, dst).map_err(|e| e.to_string());
    }
    let scale = format!("scale=w='min(iw,{})':h=-2", spec.max_w);
    let bitrate = spec.bitrate.to_string();
    let build = |nvenc: bool| {
        let mut args = vec![
            "-hide_banner".to_string(),
            "-loglevel".to_string(),
            "error".to_string(),
            "-i".to_string(),
            src_s.clone(),
            "-map".to_string(),
            "0:v:0?".to_string(),
            "-map".to_string(),
            "0:a:0?".to_string(),
            "-vf".to_string(),
            scale.clone(),
        ];
        if nvenc {
            args.extend([
                "-c:v".to_string(),
                "h264_nvenc".to_string(),
                "-preset".to_string(),
                "p4".to_string(),
                "-b:v".to_string(),
                bitrate.clone(),
                "-maxrate".to_string(),
                bitrate.clone(),
                "-bufsize".to_string(),
                (spec.bitrate * 2).to_string(),
            ]);
        } else {
            args.extend([
                "-c:v".to_string(),
                "libx264".to_string(),
                "-preset".to_string(),
                "veryfast".to_string(),
                "-b:v".to_string(),
                bitrate.clone(),
                "-maxrate".to_string(),
                bitrate.clone(),
                "-bufsize".to_string(),
                (spec.bitrate * 2).to_string(),
            ]);
        }
        args.extend(
            [
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-b:a",
                "128k",
                "-ac",
                "2",
                "-movflags",
                "+faststart",
                "-y",
            ]
            .map(String::from),
        );
        args.push(tmp_s.clone());
        args
    };
    let result = run_ffmpeg_encoder_fallback(host, build).await;
    if let Err(err) = result {
        let _ = std::fs::remove_file(&tmp);
        return Err(err);
    }
    std::fs::rename(&tmp, dst).map_err(|e| e.to_string())
}

pub async fn generate_thumbnail(host: &dyn Host, src: &Path, dst: &Path) -> Result<(), String> {
    if let Some(parent) = dst.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    let tmp = PathBuf::from(format!("{}.tmp.jpg", dst.to_string_lossy()));
    let args = vec![
        "-hide_banner".to_string(),
        "-loglevel".to_string(),
        "error".to_string(),
        "-ss".to_string(),
        "0.3".to_string(),
        "-i".to_string(),
        src.to_string_lossy().into_owned(),
        "-frames:v".to_string(),
        "1".to_string(),
        "-vf".to_string(),
        "scale=320:-2".to_string(),
        "-q:v".to_string(),
        "4".to_string(),
        "-y".to_string(),
        tmp.to_string_lossy().into_owned(),
    ];
    let output = host
        .command("ffmpeg", &args, false)
        .output()
        .await
        .map_err(|e| format!("thumbnail: {e}"))?;
    if !output.status.success() {
        let _ = std::fs::remove_file(&tmp);
        return Err(format!(
            "thumbnail: {}: {}",
            output.status,
            summarize_stderr(&String::from_utf8_lossy(&output.stderr))
        ));
    }
    std::fs::rename(&tmp, dst).map_err(|e| e.to_string())
}

pub async fn ensure_thumbnail(host: &dyn Host, src: &Path, dst: &Path) -> Result<PathBuf, String> {
    if let Ok(st) = std::fs::metadata(dst) {
        if st.len() > 0 {
            return Ok(dst.to_path_buf());
        }
    }
    generate_thumbnail(host, src, dst).await?;
    Ok(dst.to_path_buf())
}

pub async fn verify_tools(host: &dyn Host) -> Result<(), String> {
    let mut missing = Vec::new();
    for tool in ["gpu-screen-recorder", "gsr-cli", "ffmpeg", "ffprobe"] {
        let args = vec![
            "-c".to_string(),
            "command -v \"$1\" >/dev/null".to_string(),
            "sh".to_string(),
            tool.to_string(),
        ];
        let ok = host
            .command("sh", &args, false)
            .status()
            .await
            .map(|s| s.success())
            .unwrap_or(false);
        if !ok {
            missing.push(tool);
        }
    }
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "missing required host tools: {}",
            missing.join(", ")
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::host::LocalHost;

    fn has_tool(tool: &str) -> bool {
        std::process::Command::new("sh")
            .args(["-c", &format!("command -v {tool}")])
            .output()
            .map(|o| o.status.success())
            .unwrap_or(false)
    }

    #[tokio::test]
    async fn generate_probe_trim_and_share() {
        if !has_tool("ffmpeg") || !has_tool("ffprobe") {
            eprintln!("skipping media test, ffmpeg not installed");
            return;
        }
        let dir = std::env::temp_dir().join(format!("outtakes-core-media-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let src = dir.join("in.mp4");
        let status = std::process::Command::new("ffmpeg")
            .args([
                "-hide_banner",
                "-loglevel",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "color=c=red:s=160x90:d=2",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=2",
                "-c:v",
                "libx264",
                "-pix_fmt",
                "yuv420p",
                "-c:a",
                "aac",
                "-shortest",
            ])
            .arg(&src)
            .status()
            .unwrap();
        assert!(status.success());
        let info = probe_media(&LocalHost, &src).await.unwrap();
        assert!(info.duration > 1.5);
        assert_eq!(info.width, 160);
        assert_eq!(info.audio_streams, 1);
        let trimmed = dir.join("trim.mp4");
        let out = trim_exact(&LocalHost, &src, &trimmed, 0.2, 1.2, &info)
            .await
            .unwrap();
        assert!(out.duration > 0.5);
        let share = dir.join("share.mp4");
        encode_share(&LocalHost, &src, &share, "small")
            .await
            .unwrap();
        assert!(share.exists());
        let _ = std::fs::remove_dir_all(&dir);
    }
}
