use crate::config::{AudioConfig, ExtraTrack, sanitize_app_name};

/// PipeWire application name Discord uses for voice call audio.
const DISCORD_VOICE_APP: &str = "WEBRTC VoiceEngine";

/// One GSR audio source track before the derived mix is added.
#[derive(Clone, Debug, PartialEq)]
pub struct TrackSpec {
    pub name: String,
    pub arg: String,
}

/// Returns the source tracks configured in gsr_args order.
pub fn build_audio_tracks(cfg: &AudioConfig) -> Vec<TrackSpec> {
    let mut tracks = Vec::new();
    if cfg.mic_enabled {
        let device = cfg.mic_device.trim();
        let arg = if device.is_empty() {
            "name:Mic|default_input".to_string()
        } else {
            let device = device.strip_prefix("device:").unwrap_or(device);
            format!("name:Mic|device:{device}")
        };
        tracks.push(TrackSpec {
            name: "Mic".to_string(),
            arg,
        });
    }
    if cfg.game_enabled {
        let mut parts = vec!["name:Game".to_string()];
        let mut exclusions = crate::config::normalize_names(&cfg.exclusions);
        if exclusions.is_empty() {
            exclusions = vec!["__clip_no_such_application__".to_string()];
        }
        for name in exclusions {
            parts.push(format!("app-inverse:{name}"));
        }
        tracks.push(TrackSpec {
            name: "Game".to_string(),
            arg: parts.join("|"),
        });
    }
    if cfg.discord_enabled {
        let mut parts = vec!["name:Discord".to_string()];
        let mut apps = Vec::new();
        let primary = sanitize_app_name(&cfg.discord_app);
        let primary = if primary.is_empty() {
            "discord".to_string()
        } else {
            primary
        };
        apps.push(primary);
        if !apps
            .iter()
            .any(|a| a.eq_ignore_ascii_case(DISCORD_VOICE_APP))
        {
            apps.push(DISCORD_VOICE_APP.to_string());
        }
        for app in apps {
            parts.push(format!("app:{app}"));
        }
        tracks.push(TrackSpec {
            name: "Discord".to_string(),
            arg: parts.join("|"),
        });
    }
    for extra in &cfg.extra_tracks {
        let name = extra.name.trim();
        let app = sanitize_app_name(&extra.app);
        if name.is_empty() || app.is_empty() {
            continue;
        }
        let name = name.replace('|', " ");
        tracks.push(TrackSpec {
            name: name.clone(),
            arg: format!("name:{name}|app:{app}"),
        });
    }
    tracks
}

pub fn build_audio_args(cfg: &AudioConfig) -> Vec<String> {
    let mut args = Vec::new();
    for track in build_audio_tracks(cfg) {
        args.push("-a".to_string());
        args.push(track.arg);
    }
    args
}

pub fn track_names(cfg: &AudioConfig) -> Vec<String> {
    build_audio_tracks(cfg)
        .into_iter()
        .map(|t| t.name)
        .collect()
}

/// Parses "Name=app; Name2=app2" from Settings.
pub fn parse_extra_tracks_inline(text: &str) -> Result<Vec<ExtraTrack>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(Vec::new());
    }
    let mut out = Vec::new();
    for part in text.split(';') {
        let part = part.trim();
        if part.is_empty() {
            continue;
        }
        let Some((name, app)) = part.split_once('=') else {
            return Err(format!("extra track {part:?} must be Name=app"));
        };
        let name = name.trim();
        let app = sanitize_app_name(app);
        if name.is_empty() || app.is_empty() {
            return Err(format!("extra track {part:?} must be Name=app"));
        }
        out.push(ExtraTrack {
            name: name.to_string(),
            app,
        });
    }
    Ok(out)
}

pub fn format_extra_tracks_inline(tracks: &[ExtraTrack]) -> String {
    tracks
        .iter()
        .filter(|t| !t.name.trim().is_empty() && !t.app.trim().is_empty())
        .map(|t| format!("{}={}", t.name.trim(), sanitize_app_name(&t.app)))
        .collect::<Vec<_>>()
        .join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn builds_default_tracks() {
        let cfg = AudioConfig::default();
        let names = track_names(&cfg);
        assert_eq!(names, vec!["Mic", "Game", "Discord"]);
        let tracks = build_audio_tracks(&cfg);
        assert_eq!(tracks[0].arg, "name:Mic|default_input");
        assert!(tracks[1].arg.contains("name:Game|app-inverse:discord"));
        assert_eq!(
            tracks[2].arg,
            "name:Discord|app:discord|app:WEBRTC VoiceEngine"
        );
    }

    #[test]
    fn discord_track_aliases_voice_stream_once() {
        let cfg = AudioConfig {
            discord_app: "vesktop".to_string(),
            ..Default::default()
        };
        let tracks = build_audio_tracks(&cfg);
        assert_eq!(
            tracks[2].arg,
            "name:Discord|app:vesktop|app:WEBRTC VoiceEngine"
        );
        let cfg = AudioConfig {
            discord_app: "webrtc voiceengine".to_string(),
            ..Default::default()
        };
        let tracks = build_audio_tracks(&cfg);
        assert_eq!(tracks[2].arg, "name:Discord|app:webrtc voiceengine");
    }

    #[test]
    fn parses_extra_tracks() {
        let tracks = parse_extra_tracks_inline("Music=spotify; Chat=app:discord").unwrap();
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks[0].name, "Music");
        assert_eq!(tracks[1].app, "discord");
        assert!(parse_extra_tracks_inline("broken").is_err());
        assert_eq!(
            format_extra_tracks_inline(&tracks),
            "Music=spotify; Chat=discord"
        );
    }
}
