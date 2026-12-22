//! Minimal `key = value` files. Lines that make no sense are skipped.
use std::collections::HashMap;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Ini(HashMap<String, String>);

impl Ini {
    pub fn parse(text: &str) -> Self {
        let mut map = HashMap::new();
        for line in text.trim_start_matches('\u{feff}').lines() {
            let line = line.trim();
            if line.starts_with('#') || line.starts_with(';') {
                continue;
            }
            if let Some((k, v)) = line.split_once('=') {
                map.insert(k.trim().to_ascii_lowercase(), v.trim().to_string());
            }
        }
        Ini(map)
    }

    pub fn get(&self, key: &str) -> Option<&str> {
        self.0.get(key).map(String::as_str).filter(|v| !v.is_empty())
    }

    /// A finite number clamped to `lo..=hi`, or `default`.
    pub fn num(&self, key: &str, default: f32, lo: f32, hi: f32) -> f32 {
        self.get(key)
            .and_then(|v| v.parse::<f32>().ok())
            .filter(|n| n.is_finite())
            .map_or(default, |n| n.clamp(lo, hi))
    }

    /// `#rrggbb`
    pub fn rgb(&self, key: &str) -> Option<[u8; 3]> {
        let hex = self.get(key)?.strip_prefix('#')?;
        if hex.len() != 6 || !hex.is_ascii() {
            return None;
        }
        let n = u32::from_str_radix(hex, 16).ok()?;
        Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
    }
}

/// Replace (or append) one key and leave every other line alone.
pub fn set_key(text: &str, key: &str, value: &str) -> String {
    let mut done = false;
    let mut out: Vec<String> = Vec::new();
    for line in text.trim_start_matches('\u{feff}').lines() {
        let same = line.split_once('=').is_some_and(|(k, _)| k.trim().eq_ignore_ascii_case(key));
        if same && !done {
            out.push(format!("{key} = {value}"));
            done = true;
        } else if !same {
            out.push(line.to_string());
        }
    }
    if !done {
        out.push(format!("{key} = {value}"));
    }
    out.join("\n") + "\n"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_and_clamps() {
        let c = Ini::parse("\u{feff}Noise=150\r\n# light=3\r\nlight = abc\r\nbg=#0a0B0c\r\nbad\nempty=");
        assert_eq!(c.num("noise", 1.0, 0.0, 100.0), 100.0);
        assert_eq!(c.num("light", 7.0, 0.0, 100.0), 7.0);
        assert_eq!(c.rgb("bg"), Some([10, 11, 12]));
        assert_eq!(c.get("empty"), None);
    }

    #[test]
    fn set_key_keeps_the_rest() {
        let t = set_key("# hi\nwall = a\nwall.2 = b\n", "wall", "c");
        assert_eq!(t, "# hi\nwall = c\nwall.2 = b\n");
        assert_eq!(set_key("", "wall", "x"), "wall = x\n");
    }
}
