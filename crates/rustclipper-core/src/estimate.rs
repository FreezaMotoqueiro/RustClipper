//! Estimativas de consumo exibidas na interface.

/// `(bitrate total × duração) / 8`, com uma margem para um GOP extra.
pub fn replay_bytes(video_kbps: u32, audio_kbps: u32, seconds: u32, gop_seconds: f64) -> u64 {
    let bits = (video_kbps as f64 + audio_kbps as f64) * 1000.0;
    (bits * (seconds as f64 + gop_seconds) / 8.0) as u64
}

pub fn file_bytes(video_kbps: u32, audio_kbps: u32, seconds: u64) -> u64 {
    (video_kbps as u64 + audio_kbps as u64) * 1000 * seconds / 8
}

/// Tamanho legível, com o separador decimal do idioma da interface.
pub fn human_bytes(bytes: u64) -> String {
    sized(bytes).replace('.', crate::i18n::tr("format.decimal"))
}

fn sized(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1000.0 && unit < UNITS.len() - 1 {
        value /= 1000.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else if value < 10.0 {
        format!("{value:.2} {}", UNITS[unit])
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

pub fn clock(seconds: f64) -> String {
    let s = seconds.max(0.0) as u64;
    if s >= 3600 {
        format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60)
    } else {
        format!("{:02}:{:02}", s / 60, s % 60)
    }
}

/// Duração curta para rótulos: `30 s`, `2 min`, `1 min 15 s`.
pub fn short(secs: u32) -> String {
    match (secs / 60, secs % 60) {
        (0, s) => format!("{s} s"),
        (m, 0) => format!("{m} min"),
        (m, s) => format!("{m} min {s} s"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn durations_are_short() {
        assert_eq!([short(30), short(60), short(75)], ["30 s", "1 min", "1 min 15 s"]);
    }

    #[test]
    fn matches_the_reference_table() {
        for (mbps, gb) in [(10, 1.125), (20, 2.25), (30, 3.375), (50, 5.625), (100, 11.25)] {
            assert_eq!(replay_bytes(mbps * 1000, 0, 900, 0.0), (gb * 1e9) as u64);
        }
    }

    #[test]
    fn formats() {
        assert_eq!(sized(512), "512 B");
        assert_eq!(sized(1_125_000_000), "1.12 GB");
        assert_eq!(clock(75.9), "01:15");
        assert_eq!(clock(3661.0), "1:01:01");
    }
}
