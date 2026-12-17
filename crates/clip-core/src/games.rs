use std::collections::HashSet;
use std::path::Path;

use serde::{Deserialize, Serialize};

use crate::host::Host;

const BUNDLED_GAMES_JSON: &str = include_str!("../assets/games.json");
const HOST_SCAN_SCRIPT: &str = r#"for p in /proc/[0-9]*; do
  pid=${p#/proc/}
  comm=$(cat "$p/comm" 2>/dev/null) || continue
  exe=$(readlink "$p/exe" 2>/dev/null)
  argv0=$(tr '\0' '\n' < "$p/cmdline" 2>/dev/null | head -n1)
  printf '%s\t%s\t%s\t%s\n' "$pid" "$comm" "$exe" "$argv0"
done"#;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Game {
    pub name: String,
    #[serde(default)]
    pub matches: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Default)]
pub struct CustomGame {
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub matches: Vec<String>,
}

pub fn normalize_custom_game(mut g: CustomGame) -> CustomGame {
    g.name = g.name.trim().to_string();
    let mut matches = Vec::new();
    let mut seen = HashSet::new();
    for m in &g.matches {
        let m = m.trim().to_string();
        if m.is_empty() {
            continue;
        }
        if seen.insert(m.to_lowercase()) {
            matches.push(m);
        }
    }
    g.matches = matches;
    g
}

pub fn bundled_games() -> Vec<Game> {
    serde_json::from_str(BUNDLED_GAMES_JSON).unwrap_or_default()
}

/// Bundled games followed by user custom games, custom shadowing by name.
pub fn all_games(custom: &[CustomGame]) -> Vec<Game> {
    let bundled = bundled_games();
    let custom_names: HashSet<String> = custom
        .iter()
        .map(|c| c.name.trim().to_lowercase())
        .collect();
    let mut out: Vec<Game> = bundled
        .into_iter()
        .filter(|g| !custom_names.contains(&g.name.trim().to_lowercase()))
        .collect();
    for c in custom {
        let c = normalize_custom_game(c.clone());
        if c.name.is_empty() || c.matches.is_empty() {
            continue;
        }
        out.push(Game {
            name: c.name,
            matches: c.matches,
        });
    }
    out
}

#[derive(Clone, Debug)]
pub struct ProcessResult {
    pub pid: String,
    pub game: String,
}

#[derive(Clone, Debug)]
pub struct ProcInfo {
    pub pid: String,
    pub candidates: Vec<String>,
}

/// Case-insensitive exact match of process identity against game match lists.
pub fn match_process(games: &[Game], candidates: &[String]) -> String {
    let mut normalized = Vec::new();
    for c in candidates {
        let c = c.trim();
        if c.is_empty() {
            continue;
        }
        normalized.push(c.to_lowercase());
        if let Some(base) = Path::new(c).file_name() {
            normalized.push(base.to_string_lossy().to_lowercase());
        }
    }
    if normalized.is_empty() {
        return String::new();
    }
    for g in games {
        for m in &g.matches {
            let m = m.trim().to_lowercase();
            if m.is_empty() {
                continue;
            }
            if normalized.iter().any(|c| c == &m) {
                return g.name.clone();
            }
        }
    }
    String::new()
}

pub fn detect_game_from_procs(procs: &[ProcInfo], games: &[Game]) -> String {
    let mut names = HashSet::new();
    for p in procs {
        let game = match_process(games, &p.candidates);
        if !game.is_empty() {
            names.insert(game);
        }
    }
    if names.len() == 1 {
        names.into_iter().next().unwrap_or_default()
    } else {
        String::new()
    }
}

pub async fn detect_single_game(host: &dyn Host, custom: &[CustomGame]) -> Result<String, String> {
    let procs = scan_processes(host).await?;
    Ok(detect_game_from_procs(&procs, &all_games(custom)))
}

pub async fn scan_processes(host: &dyn Host) -> Result<Vec<ProcInfo>, String> {
    if host.in_flatpak() {
        scan_host_processes(host).await
    } else {
        scan_local_processes()
    }
}

pub fn scan_local_processes() -> Result<Vec<ProcInfo>, String> {
    let entries = std::fs::read_dir("/proc").map_err(|e| e.to_string())?;
    let mut out = Vec::new();
    for entry in entries.flatten() {
        let pid = entry.file_name().to_string_lossy().into_owned();
        if !pid.chars().all(|c| c.is_ascii_digit()) || pid.is_empty() {
            continue;
        }
        let dir = Path::new("/proc").join(&pid);
        let mut info = ProcInfo {
            pid,
            candidates: Vec::new(),
        };
        if let Ok(data) = std::fs::read_to_string(dir.join("comm")) {
            info.candidates.push(data.trim().to_string());
        }
        if let Ok(target) = std::fs::read_link(dir.join("exe")) {
            info.candidates.push(target.to_string_lossy().into_owned());
        }
        if let Ok(data) = std::fs::read(dir.join("cmdline")) {
            let parts: Vec<&[u8]> = data.trim_ascii_end_matches(&0).split(|b| *b == 0).collect();
            if let Some(first) = parts.first() {
                if !first.is_empty() {
                    info.candidates
                        .push(String::from_utf8_lossy(first).into_owned());
                }
            }
        }
        if !info.candidates.is_empty() {
            out.push(info);
        }
    }
    Ok(out)
}

trait TrimNull {
    fn trim_ascii_end_matches(&self, byte: &u8) -> &[u8];
}

impl TrimNull for Vec<u8> {
    fn trim_ascii_end_matches(&self, byte: &u8) -> &[u8] {
        let mut slice: &[u8] = self;
        while slice.last() == Some(byte) {
            slice = &slice[..slice.len() - 1];
        }
        slice
    }
}

async fn scan_host_processes(host: &dyn Host) -> Result<Vec<ProcInfo>, String> {
    let args = vec!["-c".to_string(), HOST_SCAN_SCRIPT.to_string()];
    let output = host
        .command("sh", &args, false)
        .output()
        .await
        .map_err(|e| format!("host process scan: {e}"))?;
    if !output.status.success() {
        return Err(format!(
            "host process scan failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut out = Vec::new();
    for line in text.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        if fields.len() < 4 {
            continue;
        }
        let mut candidates = Vec::new();
        for f in &fields[1..] {
            if !f.trim().is_empty() {
                candidates.push((*f).to_string());
            }
        }
        out.push(ProcInfo {
            pid: fields[0].to_string(),
            candidates,
        });
    }
    Ok(out)
}

/// Parses the Settings textarea format, one game per line:
/// "Display Name | match1, match2".
pub fn parse_custom_games(text: &str) -> Result<Vec<CustomGame>, String> {
    let mut out = Vec::new();
    for (i, raw) in text.lines().enumerate() {
        let line = raw.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((name, rest)) = line.split_once('|') else {
            return Err(format!("line {}: expected Name | match1, match2", i + 1));
        };
        let name = name.trim();
        if name.is_empty() {
            return Err(format!("line {}: missing game name", i + 1));
        }
        let matches: Vec<String> = rest
            .split(',')
            .map(|m| m.trim().to_string())
            .filter(|m| !m.is_empty())
            .collect();
        if matches.is_empty() {
            return Err(format!("line {}: missing match patterns", i + 1));
        }
        out.push(CustomGame {
            name: name.to_string(),
            matches,
        });
    }
    Ok(out)
}

pub fn format_custom_games(games: &[CustomGame]) -> String {
    let mut out = String::new();
    for g in games {
        if g.name.is_empty() || g.matches.is_empty() {
            continue;
        }
        out.push_str(&format!("{} | {}\n", g.name, g.matches.join(", ")));
    }
    out
}

pub fn parse_custom_games_inline(text: &str) -> Result<Vec<CustomGame>, String> {
    let text = text.trim();
    if text.is_empty() {
        return Ok(Vec::new());
    }
    let joined = text
        .split(';')
        .map(str::trim)
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("\n");
    parse_custom_games(&joined)
}

pub fn format_custom_games_inline(games: &[CustomGame]) -> String {
    format_custom_games(games)
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty())
        .collect::<Vec<_>>()
        .join("; ")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn matches_processes_and_detects_single_game() {
        let games = vec![Game {
            name: "Overwatch 2".to_string(),
            matches: vec!["overwatch".to_string()],
        }];
        assert_eq!(
            match_process(&games, &["overwatch".to_string()]),
            "Overwatch 2"
        );
        let procs = vec![
            ProcInfo {
                pid: "1".to_string(),
                candidates: vec!["overwatch".to_string()],
            },
            ProcInfo {
                pid: "2".to_string(),
                candidates: vec!["bash".to_string()],
            },
        ];
        assert_eq!(detect_game_from_procs(&procs, &games), "Overwatch 2");
    }

    #[test]
    fn parses_and_formats_custom_games() {
        let games =
            parse_custom_games_inline("My Game | mygame, my-game.exe; Other | other").unwrap();
        assert_eq!(games.len(), 2);
        assert_eq!(games[0].matches, vec!["mygame", "my-game.exe"]);
        assert_eq!(
            format_custom_games_inline(&games),
            "My Game | mygame, my-game.exe; Other | other"
        );
    }
}
