use serde::Deserialize;
use std::collections::HashMap;

#[derive(Deserialize, Clone, Copy, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum KeyboardKind {
    Ansi,
    Iso,
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "kebab-case")]
pub enum ArrowStyle {
    #[default]
    None,
    InvertedT,
    Stacked,
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum ArrowPlacement {
    #[default]
    Under,
    Side,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Arrows {
    pub style: ArrowStyle,
    pub placement: ArrowPlacement,
    pub gap: f32,
}

impl Default for Arrows {
    fn default() -> Self {
        Self {
            style: ArrowStyle::None,
            placement: ArrowPlacement::Under,
            gap: 0.5,
        }
    }
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq, Debug, Default)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    #[default]
    Keyboard,
    Text,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Text {
    pub anchor: String,
    pub margin: i32,
    pub width: u32,
    pub size: f32,
    pub max_keys: usize,
    pub timeout_ms: u64,
    pub fade_ms: u64,
    pub background: String,
    pub text: String,
    pub combo: String,
    pub modifier: String,
    pub compose: bool,
    pub space: String,
    pub symbols: HashMap<String, String>,
    pub show: String,
    pub depth: bool,
}

impl Default for Text {
    fn default() -> Self {
        Self {
            anchor: "bottom".into(),
            margin: 24,
            width: 960,
            size: 30.0,
            max_keys: 8,
            timeout_ms: 2000,
            fade_ms: 400,
            background: "#2b2e30".into(),
            text: "#f5f5f5".into(),
            combo: "#80f294".into(),
            modifier: "#8ab4ff".into(),
            compose: true,
            space: "␣".into(),
            symbols: HashMap::new(),
            show: "all".into(),
            depth: true,
        }
    }
}

#[derive(Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct Xkb {
    pub rules: Option<String>,
    pub model: Option<String>,
    pub layout: Option<String>,
    pub variant: Option<String>,
    pub options: Option<String>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Window {
    pub anchor: String,
    pub margin: i32,
    pub layer: String,
    pub opacity: f32,
    pub output: Option<String>,
    pub dim_opacity: f32,
    pub hover_fade: bool,
}

impl Default for Window {
    fn default() -> Self {
        Self {
            anchor: "bottom-right".into(),
            margin: 8,
            layer: "top".into(),
            opacity: 1.0,
            output: None,
            dim_opacity: 0.12,
            hover_fade: false,
        }
    }
}

#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Style {
    pub unit: f32,
    pub font: String,
    pub fade_ms: u64,
    pub background: String,
    pub pinky: String,
    pub ring: String,
    pub middle: String,
    pub index_left: String,
    pub index_right: String,
    pub neutral: String,
    pub text: String,
    pub text_pressed: String,
    pub accent: String,
    pub accent_pressed: String,
    pub home_keys: Vec<String>,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            unit: 46.0,
            font: "sans-serif".into(),
            fade_ms: 450,
            background: "#1d2021".into(),
            pinky: "#b3bfff".into(),
            ring: "#b3e6ff".into(),
            middle: "#b3ffc7".into(),
            index_left: "#ffe8b3".into(),
            index_right: "#ffffb3".into(),
            neutral: "#ebebeb".into(),
            text: "#f5f5f5".into(),
            text_pressed: "#141414".into(),
            accent: "#80f294".into(),
            accent_pressed: "#007319".into(),
            home_keys: vec!["KEY_F".into(), "KEY_J".into()],
        }
    }
}

#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Legend {
    pub top_right_level: Option<u32>,
    pub bottom_right_level: Option<u32>,
}

impl Default for Legend {
    fn default() -> Self {
        Self {
            top_right_level: Some(2),
            bottom_right_level: Some(4),
        }
    }
}

#[derive(Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct KeyOverride {
    pub color: Option<String>,
    pub finger: Option<String>,
    pub caption: Option<String>,
}

#[derive(Deserialize, Clone, Debug)]
#[serde(default)]
pub struct Config {
    pub mode: Mode,
    pub text: Text,
    pub keyboard: KeyboardKind,
    pub arrows: Arrows,
    pub fn_key: bool,
    pub xkb: Xkb,
    pub window: Window,
    pub style: Style,
    pub legend: Legend,
    pub keys: HashMap<String, KeyOverride>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            mode: Mode::Keyboard,
            text: Text::default(),
            keyboard: KeyboardKind::Ansi,
            arrows: Arrows::default(),
            fn_key: false,
            xkb: Xkb::default(),
            window: Window::default(),
            style: Style::default(),
            legend: Legend::default(),
            keys: HashMap::new(),
        }
    }
}

pub fn parse_color(hex: &str) -> [f32; 3] {
    let h = hex.trim_start_matches('#');
    let v = u32::from_str_radix(h, 16).unwrap_or(0xff00ff);
    [
        ((v >> 16) & 0xff) as f32 / 255.0,
        ((v >> 8) & 0xff) as f32 / 255.0,
        (v & 0xff) as f32 / 255.0,
    ]
}

impl Config {
    pub fn path(explicit: Option<&std::path::Path>) -> std::path::PathBuf {
        match explicit {
            Some(p) => p.to_path_buf(),
            None => {
                let base = std::env::var_os("XDG_CONFIG_HOME")
                    .map(std::path::PathBuf::from)
                    .or_else(|| {
                        std::env::var_os("HOME")
                            .map(|h| std::path::PathBuf::from(h).join(".config"))
                    })
                    .unwrap_or_default();
                base.join("keyglow/config.toml")
            }
        }
    }

    pub fn load(path: Option<&std::path::Path>) -> anyhow::Result<Config> {
        let path = Self::path(path);
        match std::fs::read_to_string(&path) {
            Ok(text) => Ok(toml::from_str(&text)?),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(Config::default()),
            Err(e) => Err(e.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn empty_file_gives_defaults() {
        let cfg: Config = toml::from_str("").unwrap();
        assert_eq!(cfg.keyboard, KeyboardKind::Ansi);
        assert_eq!(cfg.window.anchor, "bottom-right");
        assert_eq!(cfg.legend.bottom_right_level, Some(4));
    }

    #[test]
    fn partial_file_overrides_only_what_it_sets() {
        let cfg: Config = toml::from_str("keyboard = \"iso\"\n[xkb]\nlayout = \"fr\"\nvariant = \"bepo\"\n[style]\nunit = 60.0\n").unwrap();
        assert_eq!(cfg.keyboard, KeyboardKind::Iso);
        assert_eq!(cfg.xkb.variant.as_deref(), Some("bepo"));
        assert_eq!(cfg.style.unit, 60.0);
        assert_eq!(cfg.style.fade_ms, 450);
    }

    #[test]
    fn colors_parse_with_and_without_hash() {
        assert_eq!(parse_color("#ff0000"), [1.0, 0.0, 0.0]);
        assert_eq!(parse_color("00ff00"), [0.0, 1.0, 0.0]);
    }

    #[test]
    fn dim_defaults_and_overrides() {
        let cfg: Config = toml::from_str("").unwrap();
        assert_eq!(cfg.window.dim_opacity, 0.12);
        assert!(!cfg.window.hover_fade);
        let cfg: Config =
            toml::from_str("[window]\ndim_opacity = 0.0\nhover_fade = true\n").unwrap();
        assert_eq!(cfg.window.dim_opacity, 0.0);
        assert!(cfg.window.hover_fade);
    }

    #[test]
    fn arrows_parse() {
        let cfg: Config = toml::from_str("[arrows]\nstyle = \"inverted-t\"\ngap = 1.0\n").unwrap();
        assert_eq!(cfg.arrows.style, ArrowStyle::InvertedT);
        assert_eq!(Config::default().arrows.style, ArrowStyle::None);
        assert_eq!(Config::default().arrows.placement, ArrowPlacement::Under);
    }

    #[test]
    fn text_mode_parses() {
        let cfg: Config = toml::from_str("mode = \"text\"\n[text]\nmax_keys = 5\n").unwrap();
        assert_eq!(cfg.mode, Mode::Text);
        assert_eq!(cfg.text.max_keys, 5);
        assert_eq!(cfg.text.timeout_ms, 2000);
    }

    #[test]
    fn key_overrides_and_output_parse() {
        let text = "[window]\noutput = \"focused\"\n[keys.KEY_CAPSLOCK]\ncaption = \"Esc\"\ncolor = \"#ff8800\"\n[keys.KEY_A]\nfinger = \"none\"\n";
        let cfg: Config = toml::from_str(text).unwrap();
        assert_eq!(cfg.window.output.as_deref(), Some("focused"));
        assert_eq!(cfg.window.layer, "top");
        assert_eq!(cfg.keys["KEY_CAPSLOCK"].caption.as_deref(), Some("Esc"));
        assert_eq!(cfg.keys["KEY_A"].finger.as_deref(), Some("none"));
    }
}
