use outtakes_core::Host;
use outtakes_rpc::AudioDevice;

/// Asks GSR for the audio devices it can capture.
pub async fn list_audio_devices(host: &dyn Host) -> Vec<AudioDevice> {
    let args = vec!["--list-audio-devices".to_string()];
    let output = match tokio::time::timeout(
        std::time::Duration::from_secs(3),
        host.command("gpu-screen-recorder", &args, false).output(),
    )
    .await
    {
        Ok(Ok(out)) if out.status.success() => out,
        _ => return Vec::new(),
    };
    let mut devices = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for raw in String::from_utf8_lossy(&output.stdout).lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let Some((name, desc)) = line.split_once('|') else {
            continue;
        };
        let name = name.trim();
        if name.is_empty() || !seen.insert(name.to_string()) {
            continue;
        }
        devices.push(AudioDevice {
            name: name.to_string(),
            description: desc.trim().to_string(),
        });
    }
    devices
}

/// Asks GSR which application audio streams exist right now.
pub async fn list_app_streams(host: &dyn Host) -> Vec<String> {
    let args = vec!["--list-application-audio".to_string()];
    let output = match tokio::time::timeout(
        std::time::Duration::from_secs(3),
        host.command("gpu-screen-recorder", &args, false).output(),
    )
    .await
    {
        Ok(Ok(out)) if out.status.success() => out,
        _ => return Vec::new(),
    };
    let mut streams = Vec::new();
    let mut seen = std::collections::HashSet::new();
    for raw in String::from_utf8_lossy(&output.stdout).lines() {
        let name = raw.trim();
        if name.is_empty() {
            continue;
        }
        if seen.insert(name.to_lowercase()) {
            streams.push(name.to_string());
        }
    }
    streams
}
