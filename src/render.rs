use cosmic_text::{
    Attrs, Buffer, Color as TextColor, Family, FontSystem, Metrics, Shaping, SwashCache,
};
use std::collections::HashMap;
use std::rc::Rc;
use tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Paint, PathBuilder, Pixmap, Point, SpreadMode,
    Transform,
};

use crate::config::{Config, parse_color};
use crate::keymap::Keymap;
use crate::layout::{KeyShape, Layout, Rect};
use crate::strip::{CapKind, DrawItem};

type Rgb = [f32; 3];

struct Shaped {
    width: f32,
    rects: Vec<(i32, i32, u32, u32, u8)>,
    ink: Option<(i32, i32)>,
}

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
    TopLeft,
    TopRight,
    BottomRight,
}

pub struct Renderer {
    fonts: FontSystem,
    swash: SwashCache,
    family: String,
    shaped: HashMap<(String, u32), Rc<Shaped>>,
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
    alpha: f32,
    symbols: HashMap<String, String>,
    strip_size: f32,
    strip_width: u32,
    strip_bg: Rgb,
    strip_fg: Rgb,
    strip_combo: Rgb,
    strip_mod: Rgb,
    strip_depth: bool,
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
            shaped: HashMap::new(),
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
            alpha: 1.0,
            symbols: cfg.text.symbols.clone(),
            strip_size: cfg.text.size,
            strip_width: cfg.text.width,
            strip_bg: parse_color(&cfg.text.background),
            strip_fg: parse_color(&cfg.text.text),
            strip_combo: parse_color(&cfg.text.combo),
            strip_mod: parse_color(&cfg.text.modifier),
            strip_depth: cfg.text.depth,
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

    pub fn strip_dimensions(&self) -> (u32, u32) {
        (self.strip_width, (self.strip_size * 2.7).ceil() as u32)
    }

    fn family(&self) -> Family<'_> {
        match self.family.as_str() {
            "sans-serif" => Family::SansSerif,
            "serif" => Family::Serif,
            "monospace" => Family::Monospace,
            name => Family::Name(name),
        }
    }

    fn shape(&mut self, text: &str, size: f32) -> Rc<Shaped> {
        let key = (text.to_string(), size.to_bits());
        if let Some(hit) = self.shaped.get(&key) {
            return hit.clone();
        }
        if self.shaped.len() > 4096 {
            self.shaped.clear();
        }
        let mut buffer = Buffer::new(&mut self.fonts, Metrics::new(size, size * 1.2));
        buffer.set_size(None, None);
        let attrs = Attrs::new().family(self.family());
        buffer.set_text(text, &attrs, Shaping::Advanced, None);
        buffer.shape_until_scroll(&mut self.fonts, false);
        let width = buffer
            .layout_runs()
            .map(|r| r.line_w)
            .fold(0.0_f32, f32::max);
        let mut rects = Vec::new();
        buffer.draw(
            &mut self.fonts,
            &mut self.swash,
            TextColor::rgb(0, 0, 0),
            |gx, gy, gw, gh, col| {
                if col.a() != 0 {
                    rects.push((gx, gy, gw, gh, col.a()));
                }
            },
        );
        let ink = rects
            .iter()
            .map(|r| (r.0, r.0 + r.2 as i32))
            .reduce(|a, b| (a.0.min(b.0), a.1.max(b.1)));
        let shaped = Rc::new(Shaped { width, rects, ink });
        self.shaped.insert(key, shaped.clone());
        shaped
    }

    fn text_width(&mut self, text: &str, size: f32) -> f32 {
        self.shape(text, size).width
    }

    pub fn draw_strip(&mut self, pixmap: &mut Pixmap, scale: f32, items: &[DrawItem]) {
        pixmap.fill(Color::TRANSPARENT);
        if items.is_empty() {
            return;
        }
        let size = self.strip_size * scale;
        let cap_h = size * 1.75;
        let pad_x = size * 0.65;
        let gap_in = size * 0.2;
        let gap_out = size * 0.5;
        let max_w = pixmap.width() as f32 - size;

        let mut laid: Vec<(Vec<(String, CapKind, f32)>, f32)> = Vec::new();
        for item in items {
            let mut parts = Vec::new();
            let mut total = 0.0;
            for (label, kind) in &item.parts {
                let label = if *kind == CapKind::Text {
                    self.tail(label, size, max_w * 0.7 - 2.0 * pad_x)
                } else {
                    label.clone()
                };
                let w = (self.text_width(&label, size) + 2.0 * pad_x).max(cap_h);
                total += w;
                parts.push((label, *kind, w));
            }
            total += gap_in * (parts.len() - 1) as f32;
            laid.push((parts, total));
        }
        let mut first = 0;
        let width_of = |from: usize, laid: &Vec<(Vec<(String, CapKind, f32)>, f32)>| -> f32 {
            laid[from..].iter().map(|(_, w)| *w).sum::<f32>()
                + gap_out * (laid.len() - from - 1) as f32
        };
        while first + 1 < laid.len() && width_of(first, &laid) > max_w {
            first += 1;
        }
        let total = width_of(first, &laid);
        let mut x = (pixmap.width() as f32 - total) / 2.0;
        let y = (pixmap.height() as f32 - cap_h) / 2.0;
        for (item, (parts, width)) in items[first..].iter().zip(laid.into_iter().skip(first)) {
            let dy = (1.0 - item.enter) * size * 0.45;
            let alpha = item.alpha * (0.2 + 0.8 * item.enter);
            let mut cx = x;
            for (label, kind, w) in parts {
                self.draw_cap(pixmap, &label, kind, cx, y + dy, w, cap_h, size, alpha);
                cx += w + gap_in;
            }
            x += width + gap_out;
        }
    }

    fn tail(&mut self, text: &str, size: f32, limit: f32) -> String {
        if self.text_width(text, size) <= limit {
            return text.to_string();
        }
        let chars: Vec<char> = text.chars().collect();
        for start in 1..chars.len() {
            let candidate: String = std::iter::once('…')
                .chain(chars[start..].iter().copied())
                .collect();
            if self.text_width(&candidate, size) <= limit {
                return candidate;
            }
        }
        "…".to_string()
    }

    fn draw_cap(
        &mut self,
        pixmap: &mut Pixmap,
        label: &str,
        kind: CapKind,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        size: f32,
        alpha: f32,
    ) {
        let radius = size * 0.34;
        let lift = if self.strip_depth && kind != CapKind::Text {
            size * 0.09
        } else {
            0.0
        };
        let (top, bottom, ink) = match kind {
            CapKind::Key => (
                mix(self.strip_bg, [1.0; 3], 0.16),
                mix(self.strip_bg, [1.0; 3], 0.05),
                self.strip_fg,
            ),
            CapKind::Modifier => (
                mix(self.strip_bg, self.strip_mod, 0.55),
                mix(self.strip_bg, self.strip_mod, 0.35),
                [1.0, 1.0, 1.0],
            ),
            CapKind::Combo => (
                mix(self.strip_bg, self.strip_combo, 0.42),
                mix(self.strip_bg, self.strip_combo, 0.22),
                [1.0, 1.0, 1.0],
            ),
            CapKind::Text => (self.strip_bg, self.strip_bg, self.strip_fg),
        };
        if kind == CapKind::Text {
            self.fill_round(
                pixmap,
                x,
                y,
                w,
                h,
                radius,
                mix(self.strip_bg, [0.0; 3], 0.15),
                0.88 * alpha,
            );
        } else {
            if self.strip_depth {
                self.fill_round(
                    pixmap,
                    x,
                    y + lift * 1.6,
                    w,
                    h,
                    radius,
                    [0.0; 3],
                    0.35 * alpha,
                );
                self.fill_round(
                    pixmap,
                    x,
                    y + lift,
                    w,
                    h,
                    radius,
                    mix(bottom, [0.0; 3], 0.55),
                    alpha,
                );
            }
            self.fill_round_gradient(pixmap, x, y, w, h - lift, radius, top, bottom, alpha);
        }
        self.alpha = alpha;
        self.text(pixmap, label, x, y, w, h - lift, size, ink, Anchor::Center);
        self.alpha = 1.0;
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
            let size = match caption.as_str() {
                "⮐" => 0.40,
                "▲" | "▼" | "◀" | "▶" => 0.20,
                c if c.chars().count() == 1 => 0.30,
                _ => 0.26,
            };
            let shown = self.symbols.get(caption).unwrap_or(caption).clone();
            self.text(pixmap, &shown, x, y, w, h, u * size, ink, Anchor::Center);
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
                self.text(
                    pixmap,
                    &current,
                    x,
                    y - u * 0.05,
                    w,
                    h,
                    u * 0.40,
                    ink,
                    Anchor::Center,
                );
            } else {
                self.text(pixmap, &base1, x, y, w, h, u * 0.26, faint, Anchor::TopLeft);
                self.text(
                    pixmap,
                    &base0,
                    x,
                    y - u * 0.05,
                    w,
                    h,
                    u * 0.40,
                    ink,
                    Anchor::Center,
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
                    u * 0.28,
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

    fn fill_round_gradient(
        &self,
        pixmap: &mut Pixmap,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        r: f32,
        top: Rgb,
        bottom: Rgb,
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
        let Some(path) = pb.finish() else { return };
        let color = |c: Rgb| Color::from_rgba(c[0], c[1], c[2], alpha).unwrap_or(Color::BLACK);
        let Some(shader) = LinearGradient::new(
            Point::from_xy(x, y),
            Point::from_xy(x, y + h),
            vec![
                GradientStop::new(0.0, color(top)),
                GradientStop::new(1.0, color(bottom)),
            ],
            SpreadMode::Pad,
            Transform::identity(),
        ) else {
            return;
        };
        let mut paint = Paint::default();
        paint.shader = shader;
        paint.anti_alias = true;
        pixmap.fill_path(
            &path,
            &paint,
            FillRule::Winding,
            Transform::identity(),
            None,
        );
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
        let shaped = self.shape(text, size);
        let tw = shaped.width;
        let th = size * 1.2;
        let pad = size * 0.28;
        let ink = shaped.ink;
        let cx = match ink {
            Some((lo, hi)) => x + (w - (hi - lo) as f32) / 2.0 - lo as f32,
            None => x + (w - tw) / 2.0,
        };
        let (px, py) = match anchor {
            Anchor::Center => (cx, y + (h - th) / 2.0),
            Anchor::TopLeft => (x + pad, y + size * 0.05),
            Anchor::TopRight => (x + w - tw - pad, y + size * 0.05),
            Anchor::BottomRight => (x + w - tw - pad, y + h - th - size * 0.05),
        };
        let (cr, cg, cb) = (
            (c[0] * 255.0) as u32,
            (c[1] * 255.0) as u32,
            (c[2] * 255.0) as u32,
        );
        let (ox, oy) = (px.round() as i32, py.round() as i32);
        let (pw, ph) = (pixmap.width() as i32, pixmap.height() as i32);
        let data = pixmap.data_mut();
        for &(gx, gy, gw, gh, ga) in &shaped.rects {
            let a = (ga as u32 * (self.alpha * 255.0) as u32) / 255;
            let inv = 255 - a;
            for yy in gy..gy + gh as i32 {
                for xx in gx..gx + gw as i32 {
                    let (tx, ty) = (xx + ox, yy + oy);
                    if tx < 0 || ty < 0 || tx >= pw || ty >= ph {
                        continue;
                    }
                    let i = ((ty * pw + tx) * 4) as usize;
                    data[i] = ((cr * a + data[i] as u32 * inv) / 255) as u8;
                    data[i + 1] = ((cg * a + data[i + 1] as u32 * inv) / 255) as u8;
                    data[i + 2] = ((cb * a + data[i + 2] as u32 * inv) / 255) as u8;
                    data[i + 3] = (a + data[i + 3] as u32 * inv / 255) as u8;
                }
            }
        }
    }
}
