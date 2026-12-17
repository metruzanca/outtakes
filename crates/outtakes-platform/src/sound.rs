use std::io;

use outtakes_core::{Config, Host};

const CHIME_WAV: &[u8] = include_bytes!("../../outtakes-core/assets/outtakes.wav");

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
    if !path.exists() {
        if let Err(err) = std::fs::write(&path, CHIME_WAV) {
            logf(format!("chime: write wav: {err}"));
            return;
        }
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
