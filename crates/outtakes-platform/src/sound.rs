use std::io;
use std::path::Path;

use outtakes_core::{Config, Host};

const CHIME_WAV: &[u8] = include_bytes!("../../outtakes-core/assets/outtakes.wav");

fn ensure_chime(path: &Path) -> io::Result<()> {
    match std::fs::read(path) {
        Ok(existing) if existing == CHIME_WAV => Ok(()),
        _ => std::fs::write(path, CHIME_WAV),
    }
}

/// Plays the bundled clip-saved chime through pw-play on the host.
pub async fn play_chime(
    host: &dyn Host,
    cfg: &Config,
    cache_dir: &std::path::Path,
    logf: impl Fn(String),
) {
    if !cfg.sound.enabled || cfg.sound.volume <= 0.0 {
        return;
    }
    if let Err(err) = std::fs::create_dir_all(cache_dir) {
        logf(format!("chime: cache dir: {err}"));
        return;
    }
    let path = cache_dir.join("chime.wav");
    if let Err(err) = ensure_chime(&path) {
        logf(format!("chime: write wav: {err}"));
        return;
    }
    let args = vec![
        "--volume".to_string(),
        format!("{:.2}", cfg.sound.volume),
        path.to_string_lossy().into_owned(),
    ];
    let mut cmd = host.command("pw-play", &args, false);
    cmd.stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null());
    match tokio::time::timeout(std::time::Duration::from_secs(5), cmd.status()).await {
        Ok(Ok(status)) if status.success() => {}
        Ok(Ok(status)) => logf(format!("chime: pw-play: {status}")),
        Ok(Err(err)) if err.kind() == io::ErrorKind::NotFound => {
            logf("chime: pw-play not found".to_string())
        }
        Ok(Err(err)) => logf(format!("chime: pw-play: {err}")),
        Err(_) => logf("chime: pw-play timed out".to_string()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data_offset(wav: &[u8]) -> Option<usize> {
        let mut pos = 12;
        while pos + 8 <= wav.len() {
            let id = &wav[pos..pos + 4];
            let size = u32::from_le_bytes(wav[pos + 4..pos + 8].try_into().ok()?) as usize;
            if id == b"data" {
                return Some(pos + 8);
            }
            pos = pos.checked_add(8)?.checked_add(size)?;
        }
        None
    }

    #[test]
    fn embedded_chime_is_audible() {
        let offset = data_offset(CHIME_WAV).expect("chime wav has a data chunk");
        let samples = CHIME_WAV[offset..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|b| i16::from_le_bytes(*b));
        let peak = samples.map(|s| s.unsigned_abs()).max().unwrap_or(0);
        assert!(peak > 1000, "chime peak {peak} is too quiet");
    }

    #[test]
    fn ensure_chime_replaces_stale_file() {
        let dir = std::env::temp_dir().join(format!("outtakes-chime-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("chime.wav");
        std::fs::write(&path, b"stale").unwrap();
        ensure_chime(&path).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), CHIME_WAV);
        ensure_chime(&path).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), CHIME_WAV);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
