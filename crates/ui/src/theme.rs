//! The two colour sets, from assets/palettes.json.

use std::collections::BTreeMap;

use resvg::tiny_skia::Color;
use serde::{Deserialize, Deserializer};

/// Theme names in the order Settings shows them.
pub const THEMES: [&str; 2] = ["Yinz", "Yinz Light"];

#[derive(Clone, Deserialize)]
pub struct Palette {
    #[serde(deserialize_with = "hex")]
    pub bg: Color,
    #[serde(deserialize_with = "hex")]
    pub panel: Color,
    #[serde(deserialize_with = "hex")]
    pub raised: Color,
    #[serde(deserialize_with = "hex")]
    pub line: Color,
    #[serde(deserialize_with = "hex")]
    pub text: Color,
    #[serde(deserialize_with = "hex")]
    pub quiet: Color,
    #[serde(deserialize_with = "hex")]
    pub muted: Color,
    #[serde(deserialize_with = "hex")]
    pub accent: Color,
    #[serde(deserialize_with = "hex")]
    pub good: Color,
    #[serde(deserialize_with = "hex")]
    pub bad: Color,
    /// For the bridge mark only.
    #[serde(deserialize_with = "hex")]
    pub gold: Color,
}

fn hex<'de, D: Deserializer<'de>>(d: D) -> Result<Color, D::Error> {
    let text = String::deserialize(d)?;
    let n = u32::from_str_radix(text.trim_start_matches('#'), 16).map_err(serde::de::Error::custom)?;
    Ok(Color::from_rgba8((n >> 16) as u8, (n >> 8) as u8, n as u8, 255))
}

/// The palette with this name, or the first theme's if there is none.
pub fn palette(name: &str) -> Palette {
    let mut all: BTreeMap<String, Palette> =
        serde_json::from_str(include_str!("../../../assets/palettes.json")).expect("palettes.json");
    all.remove(name).or_else(|| all.remove(THEMES[0])).expect("default theme")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn luminance(c: Color) -> f32 {
        let f = |v: f32| if v <= 0.03928 { v / 12.92 } else { ((v + 0.055) / 1.055).powf(2.4) };
        0.2126 * f(c.red()) + 0.7152 * f(c.green()) + 0.0722 * f(c.blue())
    }

    fn contrast(a: Color, b: Color) -> f32 {
        let (a, b) = (luminance(a), luminance(b));
        (a.max(b) + 0.05) / (a.min(b) + 0.05)
    }

    #[test]
    fn text_is_readable() {
        for name in THEMES {
            let p = palette(name);
            for surface in [p.bg, p.panel] {
                assert!(contrast(p.text, surface) >= 4.5, "{name}: text");
                assert!(contrast(p.quiet, surface) >= 4.5, "{name}: quiet text");
            }
            assert!(contrast(p.accent, p.panel) >= 3.0, "{name}: accent");
        }
    }
}
