use cosmic_text::{
    Attrs, Buffer, Color as TextColor, Family, FontSystem, Metrics, Shaping, SwashCache,
};
use std::collections::HashMap;
use tiny_skia::{Color, FillRule, Paint, PathBuilder, Pixmap, Transform};

use crate::config::{Config, parse_color};
use crate::keymap::Keymap;
use crate::layout::{KeyShape, Layout, Rect};

type Rgb = [f32; 3];

fn mix(a: Rgb, b: Rgb, t: f32) -> Rgb {
    [
        a[0] * (1.0 - t) + b[0] * t,
        a[1] * (1.0 - t) + b[1] * t,
        a[2] * (1.0 - t) + b[2] * t,
    ]
}

#[derive(Clone, Copy)]
enum Anchor {
    Center,
    MidLeft,
    TopLeft,
    TopRight,
    BottomLeft,
    BottomRight,
}

pub struct Renderer {
    fonts: FontSystem,
    swash: SwashCache,
    family: String,
    bg: Rgb,
    fingers: [Rgb; 5],
    neutral: Rgb,
    text: Rgb,
    text_pressed: Rgb,
    accent: Rgb,
    accent_pressed: Rgb,
    opacity: f32,
    unit: f32,
    top_right: Option<u32>,
    bottom_right: Option<u32>,
    home: Vec<u16>,
    color_override: HashMap<u16, Rgb>,
}

fn home_code(name: &str) -> Option<u16> {
    name.parse::<evdev::KeyCode>().ok().map(|k| k.code())
}

impl Renderer {
    pub fn new(cfg: &Config) -> Renderer {
        let s = &cfg.style;
        Renderer {
            fonts: FontSystem::new(),
            swash: SwashCache::new(),
            family: s.font.clone(),
            bg: parse_color(&s.background),
            fingers: [
                parse_color(&s.pinky),
                parse_color(&s.ring),
                parse_color(&s.middle),
                parse_color(&s.index_left),
                parse_color(&s.index_right),
            ],
            neutral: parse_color(&s.neutral),
            text: parse_color(&s.text),
            text_pressed: parse_color(&s.text_pressed),
            accent: parse_color(&s.accent),
            accent_pressed: parse_color(&s.accent_pressed),
            opacity: cfg.window.opacity.clamp(0.0, 1.0),
            unit: s.unit,
            top_right: cfg.legend.top_right_level,
            bottom_right: cfg.legend.bottom_right_level,
            home: s.home_keys.iter().filter_map(|n| home_code(n)).collect(),
            color_override: cfg
                .keys
                .iter()
                .filter_map(|(name, ov)| {
                    Some((home_code(name)?, parse_color(ov.color.as_deref()?)))
                })
                .collect(),
        }
    }

    pub fn size(&self, layout: &Layout) -> (u32, u32) {
        let pad = self.pad();
        (
            (layout.width * self.unit + 2.0 * pad).ceil() as u32,
            (layout.height * self.unit + 2.0 * pad).ceil() as u32,
        )
    }

    fn pad(&self) -> f32 {
        self.unit * 10.0 / 46.0
    }

    pub fn draw(
        &mut self,
        pixmap: &mut Pixmap,
        scale: f32,
        layout: &Layout,
        keymap: &Keymap,
        glow: &HashMap<u16, f32>,
    ) {
        pixmap.fill(Color::TRANSPARENT);
        let u = self.unit * scale;
        let pad = self.pad() * scale;
        let (pw, ph) = (pixmap.width() as f32, pixmap.height() as f32);
        self.fill_round(
            pixmap,
            0.0,
            0.0,
            pw,
            ph,
            12.0 * scale * self.unit / 46.0,
            self.bg,
            self.opacity,
        );
        let latched = keymap.latched();
        for key in &layout.keys {
            let mut g = glow.get(&key.code).copied().unwrap_or(0.0);
            if latched && keymap.is_latch_key(key.code) {
                g = 1.0;
            }
            let rects: Vec<Rect> = key
                .rects
                .iter()
                .map(|r| Rect {
                    x: pad + r.x * u,
                    y: pad + r.y * u,
                    w: r.w * u,
                    h: r.h * u,
                })
                .collect();
            self.draw_key(pixmap, key, &rects, u, g, keymap);
        }
    }

    fn draw_key(
        &mut self,
        pixmap: &mut Pixmap,
        key: &KeyShape,
        rects: &[Rect],
        u: f32,
        g: f32,
        keymap: &Keymap,
    ) {
        let gap = u * 4.0 / 46.0;
        let (mut base, mut rest_mix) = match (key.finger, key.labelled) {
            (Some(f), _) => (self.fingers[f], 0.40),
            (None, true) => (self.neutral, 0.20),
            (None, false) => (mix(self.neutral, [0.0; 3], 0.12), 0.14),
        };
        if let Some(c) = self.color_override.get(&key.code) {
            base = *c;
            rest_mix = 0.40;
        }
        let rest = mix(self.bg, base, rest_mix);
        let fill = mix(rest, base, g);
        let ink = mix(self.text, self.text_pressed, g);
        let accent = mix(self.accent, self.accent_pressed, g);
        let faint = mix(
            mix(self.text, [0.8; 3], 0.5),
            mix(self.text_pressed, [0.25; 3], 0.5),
            g,
        );
        let radius = u * 6.0 / 46.0;
        for r in rects {
            self.fill_round(pixmap, r.x, r.y, r.w - gap, r.h - gap, radius, fill, 1.0);
        }
        let main_rect = *rects.last().unwrap();
        let (x, y, w, h) = (
            main_rect.x,
            main_rect.y,
            main_rect.w - gap,
            main_rect.h - gap,
        );

        if let Some(caption) = &key.caption {
            self.text(pixmap, caption, x, y, w, h, u * 0.26, ink, Anchor::Center);
            return;
        }
        if !key.labelled {
            return;
        }
        if self.home.contains(&key.code) {
            let bar = Rect {
                x: x + w / 2.0 - u * 0.15,
                y: y + h - u * 0.13,
                w: u * 0.30,
                h: u * 0.045,
            };
            self.fill_round(pixmap, bar.x, bar.y, bar.w, bar.h, bar.h / 2.0, ink, 0.85);
        }

        let base0 = keymap.level(key.code, 0);
        let base1 = keymap.level(key.code, 1);
        let current = keymap.current(key.code);
        let letter = base0.chars().count() == 1 && base0.chars().all(|c| c.is_alphabetic());
        let base_view = current == base0 || (letter && current == base1);

        if base_view {
            if letter {
                self.text(pixmap, &current, x, y, w, h, u * 0.45, ink, Anchor::MidLeft);
            } else {
                self.text(pixmap, &base1, x, y, w, h, u * 0.35, ink, Anchor::TopLeft);
                self.text(
                    pixmap,
                    &base0,
                    x,
                    y,
                    w,
                    h,
                    u * 0.35,
                    ink,
                    Anchor::BottomLeft,
                );
            }
            if let Some(l) = self.top_right {
                let s = keymap.level(key.code, l);
                self.text(pixmap, &s, x, y, w, h, u * 0.24, faint, Anchor::TopRight);
            }
            if let Some(l) = self.bottom_right {
                let s = keymap.level(key.code, l);
                self.text(
                    pixmap,
                    &s,
                    x,
                    y,
                    w,
                    h,
                    u * 0.33,
                    accent,
                    Anchor::BottomRight,
                );
            }
        } else if current.is_empty() {
            let shown = &base0;
            self.text(pixmap, shown, x, y, w, h, u * 0.30, faint, Anchor::Center);
        } else {
            self.text(pixmap, &current, x, y, w, h, u * 0.52, ink, Anchor::Center);
            let hint = &base0;
            self.text(pixmap, hint, x, y, w, h, u * 0.24, faint, Anchor::TopLeft);
        }
    }

    fn fill_round(
        &self,
        pixmap: &mut Pixmap,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        c: Rgb,
        alpha: f32,
    ) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        let r = r.min(w / 2.0).min(h / 2.0);
        let mut pb = PathBuilder::new();
        pb.move_to(x + r, y);
        pb.line_to(x + w - r, y);
        pb.quad_to(x + w, y, x + w, y + r);
        pb.line_to(x + w, y + h - r);
        pb.quad_to(x + w, y + h, x + w - r, y + h);
        pb.line_to(x + r, y + h);
        pb.quad_to(x, y + h, x, y + h - r);
        pb.line_to(x, y + r);
        pb.quad_to(x, y, x + r, y);
        pb.close();
        if let Some(path) = pb.finish() {
            let mut paint = Paint::default();
            paint.set_color(Color::from_rgba(c[0], c[1], c[2], alpha).unwrap_or(Color::BLACK));
            paint.anti_alias = true;
            pixmap.fill_path(
                &path,
                &paint,
                FillRule::Winding,
                Transform::identity(),
                None,
            );
        }
    }

    fn text(
        &mut self,
        pixmap: &mut Pixmap,
        text: &str,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        size: f32,
        c: Rgb,
        anchor: Anchor,
    ) {
        if text.is_empty() {
            return;
        }
        let metrics = Metrics::new(size, size * 1.2);
        let mut buffer = Buffer::new(&mut self.fonts, metrics);
        buffer.set_size(None, None);
        let family = match self.family.as_str() {
            "sans-serif" => Family::SansSerif,
            "serif" => Family::Serif,
            "monospace" => Family::Monospace,
            name => Family::Name(name),
        };
        buffer.set_text(text, &Attrs::new().family(family), Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.fonts, false);
        let tw = buffer
            .layout_runs()
            .map(|r| r.line_w)
            .fold(0.0_f32, f32::max);
        let th = size * 1.2;
        let pad = size * 0.28;
        let (px, py) = match anchor {
            Anchor::Center => (x + (w - tw) / 2.0, y + (h - th) / 2.0),
            Anchor::MidLeft => (x + pad * 1.4, y + (h - th) / 2.0),
            Anchor::TopLeft => (x + pad, y + size * 0.05),
            Anchor::TopRight => (x + w - tw - pad, y + size * 0.05),
            Anchor::BottomLeft => (x + pad, y + h - th - size * 0.05),
            Anchor::BottomRight => (x + w - tw - pad, y + h - th - size * 0.05),
        };
        let color = TextColor::rgb(
            (c[0] * 255.0) as u8,
            (c[1] * 255.0) as u8,
            (c[2] * 255.0) as u8,
        );
        let (ox, oy) = (px.round() as i32, py.round() as i32);
        let (pw, ph) = (pixmap.width() as i32, pixmap.height() as i32);
        let data = pixmap.data_mut();
        buffer.draw(
            &mut self.fonts,
            &mut self.swash,
            color,
            |gx, gy, gw, gh, col| {
                let a = col.a() as u32;
                if a == 0 {
                    return;
                }
                for yy in gy..gy + gh as i32 {
                    for xx in gx..gx + gw as i32 {
                        let (tx, ty) = (xx + ox, yy + oy);
                        if tx < 0 || ty < 0 || tx >= pw || ty >= ph {
                            continue;
                        }
                        let i = ((ty * pw + tx) * 4) as usize;
                        let inv = 255 - a;
                        data[i] = ((col.r() as u32 * a + data[i] as u32 * inv) / 255) as u8;
                        data[i + 1] = ((col.g() as u32 * a + data[i + 1] as u32 * inv) / 255) as u8;
                        data[i + 2] = ((col.b() as u32 * a + data[i + 2] as u32 * inv) / 255) as u8;
                        data[i + 3] = (a + data[i + 3] as u32 * inv / 255) as u8;
                    }
                }
            },
        );
    }
}
