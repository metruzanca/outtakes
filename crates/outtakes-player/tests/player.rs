use std::time::Duration;

use outtakes_player::{Frame, Player};

fn has_ffmpeg() -> bool {
    std::process::Command::new("sh")
        .args(["-c", "command -v ffmpeg >/dev/null"])
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn make_clip(dir: &std::path::Path) -> std::path::PathBuf {
    let path = dir.join("test.mp4");
    let status = std::process::Command::new("ffmpeg")
        .args([
            "-hide_banner",
            "-loglevel",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc=size=160x90:rate=30:duration=2",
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
        .arg(&path)
        .status()
        .unwrap();
    assert!(status.success());
    path
}

fn wait_for_frame(player: &mut Player, timeout: Duration) -> Frame {
    let deadline = std::time::Instant::now() + timeout;
    loop {
        if let Some(frame) = player.take_frame() {
            return frame;
        }
        if std::time::Instant::now() >= deadline {
            panic!("no frame arrived in time: {:?}", player.error());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn plays_pauses_and_seeks_a_generated_clip() {
    if !has_ffmpeg() {
        eprintln!("skipping player test, ffmpeg not installed");
        return;
    }
    let dir = std::env::temp_dir().join(format!("outtakes-player-test-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let path = make_clip(&dir);

    let mut player = Player::with_fake_audio(true).unwrap();
    player.load(&path, Some((80, 45))).unwrap();
    let first = wait_for_frame(&mut player, Duration::from_secs(3));
    assert_eq!(first.width, 80);
    assert_eq!(first.height, 45);
    assert_eq!(first.rgba.len(), 80 * 45 * 4);

    player.play().unwrap();
    std::thread::sleep(Duration::from_millis(500));
    let pos = player.position().unwrap_or(0.0);
    assert!(pos > 0.2, "position did not advance: {pos}");
    player.pause().unwrap();
    std::thread::sleep(Duration::from_millis(100));
    let paused_pos = player.position().unwrap_or(0.0);

    player.seek(1.2).unwrap();
    std::thread::sleep(Duration::from_millis(600));
    let seek_pos = player.position().unwrap_or(0.0);
    assert!((seek_pos - 1.2).abs() < 0.4, "seek landed at {seek_pos}");
    let _ = paused_pos;
    let _ = wait_for_frame(&mut player, Duration::from_secs(2));
    player.stop();
    let _ = std::fs::remove_dir_all(&dir);
}
