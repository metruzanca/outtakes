use std::collections::HashMap;
use std::sync::OnceLock;

fn key_codes() -> &'static HashMap<&'static str, u16> {
    static KEY_CODES: OnceLock<HashMap<&'static str, u16>> = OnceLock::new();
    KEY_CODES.get_or_init(|| {
        let mut m = HashMap::new();
        for (name, code) in [
            ("F1", 59),
            ("F2", 60),
            ("F3", 61),
            ("F4", 62),
            ("F5", 63),
            ("F6", 64),
            ("F7", 65),
            ("F8", 66),
            ("F9", 67),
            ("F10", 68),
            ("F11", 87),
            ("F12", 88),
            ("PRINT", 99),
            ("SCROLLLOCK", 70),
            ("PAUSE", 119),
            ("INSERT", 110),
            ("HOME", 102),
            ("END", 107),
            ("PAGEUP", 104),
            ("PAGEDOWN", 109),
            ("DELETE", 111),
            ("A", 30),
            ("B", 48),
            ("C", 46),
            ("D", 32),
            ("E", 18),
            ("F", 33),
            ("G", 34),
            ("H", 35),
            ("I", 23),
            ("J", 36),
            ("K", 37),
            ("L", 38),
            ("M", 50),
            ("N", 49),
            ("O", 24),
            ("P", 25),
            ("Q", 16),
            ("R", 19),
            ("S", 31),
            ("T", 20),
            ("U", 22),
            ("V", 47),
            ("W", 17),
            ("X", 45),
            ("Y", 21),
            ("Z", 44),
            ("1", 2),
            ("2", 3),
            ("3", 4),
            ("4", 5),
            ("5", 6),
            ("6", 7),
            ("7", 8),
            ("8", 9),
            ("9", 10),
            ("0", 11),
        ] {
            m.insert(name, code);
        }
        m
    })
}

pub fn normalize_key_name(name: &str) -> String {
    let name = name.trim().to_uppercase();
    let name = name.strip_prefix("KEY_").unwrap_or(&name);
    if key_codes().contains_key(name) {
        name.to_string()
    } else {
        String::new()
    }
}

pub fn key_code(name: &str) -> Option<u16> {
    let name = normalize_key_name(name);
    if name.is_empty() {
        return None;
    }
    key_codes().get(name.as_str()).copied()
}

// Alias matching the Go camel-case helper name.
#[allow(non_snake_case)]
pub fn NormalizeKeyName(name: &str) -> String {
    normalize_key_name(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalizes_and_maps_keys() {
        assert_eq!(normalize_key_name(" f9 "), "F9");
        assert_eq!(normalize_key_name("KEY_A"), "A");
        assert_eq!(key_code("F9"), Some(67));
        assert_eq!(normalize_key_name("bogus"), "");
    }
}
