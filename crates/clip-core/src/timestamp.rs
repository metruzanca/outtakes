pub const MIN_TRIM_SECONDS: f64 = 0.2;

/// Render seconds as m:ss.s for the trim fields.
pub fn format_timestamp(seconds: f64) -> String {
    let seconds = if seconds < 0.0 || seconds.is_nan() {
        0.0
    } else {
        seconds
    };
    let tenths = (seconds * 10.0).round() as i64;
    let tenths = tenths.max(0);
    let minutes = tenths / 600;
    let rem = tenths % 600;
    format!("{}:{:02}.{}", minutes, rem / 10, rem % 10)
}

/// Accepts seconds ("12.5") or clock forms ("m:ss.s", "h:mm:ss.s").
pub fn parse_timestamp(text: &str) -> Result<f64, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("timestamp is empty".to_string());
    }
    let parts: Vec<&str> = text.split(':').collect();
    if parts.len() > 3 {
        return Err(format!("invalid timestamp {text:?}"));
    }
    let mut total = 0.0;
    for (i, part) in parts.iter().enumerate() {
        let part = part.trim();
        if part.is_empty() {
            return Err(format!("invalid timestamp {text:?}"));
        }
        if i == parts.len() - 1 {
            let value: f64 = part
                .parse()
                .map_err(|_| format!("invalid timestamp {text:?}"))?;
            if value.is_nan() || value.is_infinite() || value < 0.0 {
                return Err(format!("invalid timestamp {text:?}"));
            }
            total += value;
            break;
        }
        let whole: i64 = part
            .parse()
            .map_err(|_| format!("invalid timestamp {text:?}"))?;
        if whole < 0 {
            return Err(format!("invalid timestamp {text:?}"));
        }
        if parts.len() == 3 && i == 0 {
            total += whole as f64 * 3600.0;
        } else {
            total += whole as f64 * 60.0;
        }
    }
    if total < 0.0 {
        return Err(format!("invalid timestamp {text:?}"));
    }
    Ok(total)
}

pub fn clamp_trim_start(value: f64, end: f64, duration: f64) -> f64 {
    let mut max_value = end - MIN_TRIM_SECONDS;
    if max_value > duration {
        max_value = duration;
    }
    if max_value < 0.0 {
        max_value = 0.0;
    }
    let mut value = if value < 0.0 || value.is_nan() {
        0.0
    } else {
        value
    };
    if value > max_value {
        value = max_value;
    }
    value
}

pub fn clamp_trim_end(value: f64, start: f64, duration: f64) -> f64 {
    let mut min_value = start + MIN_TRIM_SECONDS;
    if min_value > duration {
        min_value = duration;
    }
    if min_value < 0.0 {
        min_value = 0.0;
    }
    let mut value = if value > duration || value.is_nan() {
        duration
    } else {
        value
    };
    if value < min_value {
        value = min_value;
    }
    value
}

pub fn trim_range(start: f64, end: f64, duration: f64) -> (f64, f64) {
    let duration = duration.max(0.0);
    let start = clamp_trim_start(start, duration, duration);
    let end = clamp_trim_end(end, start, duration);
    let start = clamp_trim_start(start, end, duration);
    (start, end)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_and_parses_timestamps() {
        assert_eq!(format_timestamp(0.0), "0:00.0");
        assert_eq!(format_timestamp(12.34), "0:12.3");
        assert_eq!(format_timestamp(125.0), "2:05.0");
        assert_eq!(parse_timestamp("12.5").unwrap(), 12.5);
        assert_eq!(parse_timestamp("1:02.5").unwrap(), 62.5);
        assert_eq!(parse_timestamp("1:02:03.5").unwrap(), 3723.5);
        assert!(parse_timestamp("").is_err());
        assert!(parse_timestamp("a:b").is_err());
    }

    #[test]
    fn clamps_trim_ranges() {
        let (s, e) = trim_range(-1.0, 50.0, 10.0);
        assert_eq!((s, e), (0.0, 10.0));
        let s = clamp_trim_start(9.99, 10.0, 10.0);
        assert!((s - 9.8).abs() < 1e-9);
        let e = clamp_trim_end(0.0, 0.0, 10.0);
        assert!((e - 0.2).abs() < 1e-9);
    }
}
