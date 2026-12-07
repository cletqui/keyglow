use crate::config::{ArrowPlacement, ArrowStyle, KeyOverride, KeyboardKind};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

#[derive(Clone, Debug)]
pub struct KeyShape {
    pub code: u16,
    pub rects: Vec<Rect>,
    pub caption: Option<String>,
    pub finger: Option<usize>,
    pub labelled: bool,
}

pub struct Layout {
    pub keys: Vec<KeyShape>,
    pub width: f32,
    pub height: f32,
}

const FINGERS: [&[u16]; 5] = [
    &[2, 16, 30, 44, 11, 25, 39, 53],
    &[3, 17, 31, 45, 10, 24, 38, 52],
    &[4, 18, 32, 46, 9, 23, 37, 51],
    &[5, 6, 19, 20, 33, 34, 47, 48],
    &[7, 8, 21, 22, 35, 36, 49, 50],
];

fn finger_of(code: u16) -> Option<usize> {
    FINGERS.iter().position(|set| set.contains(&code))
}

type Item = (u16, f32, Option<&'static str>);

fn push_row(keys: &mut Vec<KeyShape>, y: f32, items: &[Item]) {
    let mut x = 0.0;
    for &(code, w, caption) in items {
        keys.push(KeyShape {
            code,
            rects: vec![Rect { x, y, w, h: 1.0 }],
            caption: caption.map(String::from),
            finger: finger_of(code),
            labelled: caption.is_none() && code != 57,
        });
        x += w;
    }
}

fn plain(codes: std::ops::RangeInclusive<u16>) -> Vec<Item> {
    codes.map(|c| (c, 1.0, None)).collect()
}

pub fn finger_index(name: &str) -> Option<Option<usize>> {
    match name {
        "pinky" => Some(Some(0)),
        "ring" => Some(Some(1)),
        "middle" => Some(Some(2)),
        "index_left" => Some(Some(3)),
        "index_right" => Some(Some(4)),
        "none" => Some(None),
        _ => None,
    }
}

impl Layout {
    pub fn add_fn(&mut self) {
        self.keys.push(KeyShape {
            code: 464,
            rects: vec![Rect {
                x: 1.2,
                y: 4.0,
                w: 1.0,
                h: 1.0,
            }],
            caption: Some("Fn".into()),
            finger: None,
            labelled: false,
        });
    }

    fn edge(&self, code: u16, right: bool) -> Option<f32> {
        self.keys.iter().find(|k| k.code == code).map(|k| {
            let r = k.rects[0];
            if right { r.x + r.w } else { r.x }
        })
    }

    pub fn align_bottom(&mut self) {
        let is_arrow = |c: u16| matches!(c, 103 | 105 | 106 | 108);
        let has_arrows = self
            .keys
            .iter()
            .any(|k| is_arrow(k.code) && k.rects[0].y >= 4.0);
        let fn_right = self.edge(44, false).unwrap_or(2.25);
        let slash = self.edge(53, false).unwrap_or(11.25);
        let altgr = self.edge(51, false).unwrap_or(9.25);
        let arrows_x = if has_arrows { slash } else { self.width };
        let aw = (self.width - arrows_x) / 3.0;
        let mut row: Vec<usize> = (0..self.keys.len())
            .filter(|&i| self.keys[i].rects[0].y >= 4.0 && !is_arrow(self.keys[i].code))
            .collect();
        row.sort_by(|&a, &b| self.keys[a].rects[0].x.total_cmp(&self.keys[b].rects[0].x));
        let span = |i: usize, keys: &mut Vec<KeyShape>, x: f32, w: f32| {
            let r = &mut keys[i].rects[0];
            r.x = x;
            r.w = w;
        };
        let mut x = 0.0;
        let mut right_keys = Vec::new();
        for &i in &row {
            let code = self.keys[i].code;
            if code == 57 {
                continue;
            }
            if self.keys[i].rects[0].x
                < self.keys[row
                    .iter()
                    .copied()
                    .find(|&j| self.keys[j].code == 57)
                    .unwrap_or(i)]
                .rects[0]
                    .x
            {
                let w = match code {
                    29 => 1.25,
                    464 => fn_right - 1.25,
                    _ => 1.0,
                };
                span(i, &mut self.keys, x, w);
                x += w;
            } else {
                right_keys.push(i);
            }
        }
        let mut rx = altgr.min(arrows_x);
        let n = right_keys.len();
        for (idx, &i) in right_keys.iter().enumerate() {
            let w = if idx + 1 == n {
                (arrows_x - rx).max(1.0)
            } else {
                1.0
            };
            span(i, &mut self.keys, rx, w);
            rx += w;
        }
        if let Some(i) = row.iter().copied().find(|&i| self.keys[i].code == 57) {
            span(i, &mut self.keys, x, altgr.min(arrows_x) - x);
        }
        for k in self
            .keys
            .iter_mut()
            .filter(|k| is_arrow(k.code) && k.rects[0].y >= 4.0)
        {
            let col = match k.code {
                105 => 0.0,
                103 | 108 => 1.0,
                _ => 2.0,
            };
            k.rects[0].x = arrows_x + col * aw;
            k.rects[0].w = aw;
        }
    }

    pub fn add_arrows(&mut self, style: ArrowStyle, placement: ArrowPlacement, gap: f32) {
        if style == ArrowStyle::None {
            return;
        }
        let (x0, w) = match placement {
            ArrowPlacement::Side => (self.width + gap.max(0.0), 1.0),
            ArrowPlacement::Under => {
                self.keys
                    .retain(|k| !(matches!(k.code, 126 | 127) && k.rects[0].y >= 4.0));
                (self.width - 3.0, 1.0)
            }
        };
        if style == ArrowStyle::InvertedT && placement == ArrowPlacement::Under {
            for k in self.keys.iter_mut().filter(|k| k.code == 54) {
                let r = &mut k.rects[0];
                r.w = (x0 + w - r.x).max(0.75);
            }
        }
        let key = |code: u16, col: f32, y: f32, h: f32, caption: &str| KeyShape {
            code,
            rects: vec![Rect {
                x: x0 + col * w,
                y,
                w,
                h,
            }],
            caption: Some(caption.into()),
            finger: None,
            labelled: false,
        };
        let shapes = match style {
            ArrowStyle::None => return,
            ArrowStyle::InvertedT => vec![
                key(105, 0.0, 4.0, 1.0, "◀"),
                key(108, 1.0, 4.0, 1.0, "▼"),
                key(106, 2.0, 4.0, 1.0, "▶"),
                key(103, 1.0, 3.0, 1.0, "▲"),
            ],
            ArrowStyle::Stacked => vec![
                key(105, 0.0, 4.0, 1.0, "◀"),
                key(103, 1.0, 4.0, 0.5, "▲"),
                key(108, 1.0, 4.5, 0.5, "▼"),
                key(106, 2.0, 4.0, 1.0, "▶"),
            ],
        };
        self.keys.extend(shapes);
        if placement == ArrowPlacement::Side {
            self.width = x0 + 3.0 * w;
        }
    }

    pub fn apply_overrides(&mut self, keys: &HashMap<String, KeyOverride>) {
        for (name, ov) in keys {
            let Ok(key) = name.parse::<evdev::KeyCode>() else {
                eprintln!("keyglow: unknown key name `{name}` in [keys]");
                continue;
            };
            let finger = match ov.finger.as_deref() {
                Some(f) => {
                    let parsed = finger_index(f);
                    if parsed.is_none() {
                        eprintln!("keyglow: unknown finger `{f}` for {name}");
                    }
                    parsed
                }
                None => None,
            };
            for shape in self.keys.iter_mut().filter(|k| k.code == key.code()) {
                if let Some(f) = finger {
                    shape.finger = f;
                }
                if let Some(c) = &ov.caption {
                    shape.caption = Some(c.clone());
                }
            }
        }
    }
}

pub fn build(kind: KeyboardKind) -> Layout {
    let mut keys = Vec::new();

    let mut r0: Vec<Item> = vec![(41, 1.0, None)];
    r0.extend(plain(2..=13));
    r0.push((14, 2.0, Some("⬅")));
    push_row(&mut keys, 0.0, &r0);

    let mut r1: Vec<Item> = vec![(15, 1.5, Some("⇥"))];
    r1.extend(plain(16..=27));
    let mut r2: Vec<Item> = vec![(58, 1.75, Some("🔒"))];
    r2.extend(plain(30..=40));
    let mut r3: Vec<Item> = Vec::new();

    match kind {
        KeyboardKind::Ansi => {
            r1.push((43, 1.5, None));
            r2.push((28, 2.25, Some("⮐")));
            r3.push((42, 2.25, Some("⬆")));
        }
        KeyboardKind::Iso => {
            r2.push((43, 1.0, None));
            r3.push((42, 1.25, Some("⬆")));
            r3.push((86, 1.0, None));
        }
    }
    r3.extend(plain(44..=53));
    r3.push((54, 2.75, Some("⬆")));

    push_row(&mut keys, 1.0, &r1);
    push_row(&mut keys, 2.0, &r2);
    push_row(&mut keys, 3.0, &r3);

    if kind == KeyboardKind::Iso {
        keys.push(KeyShape {
            code: 28,
            rects: vec![
                Rect {
                    x: 13.5,
                    y: 1.0,
                    w: 1.5,
                    h: 1.0,
                },
                Rect {
                    x: 13.75,
                    y: 2.0,
                    w: 1.25,
                    h: 1.0,
                },
            ],
            caption: Some("⮐".into()),
            finger: None,
            labelled: false,
        });
    }

    let r4: Vec<Item> = vec![
        (29, 1.25, Some("Ctrl")),
        (125, 1.25, Some("Super")),
        (56, 1.25, Some("Alt")),
        (57, 6.25, None),
        (100, 1.25, Some("AltGr")),
        (126, 1.25, Some("Super")),
        (127, 1.25, Some("☰")),
        (97, 1.25, Some("Ctrl")),
    ];
    push_row(&mut keys, 4.0, &r4);

    Layout {
        keys,
        width: 15.0,
        height: 5.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows_span_fifteen_units(kind: KeyboardKind) {
        let layout = build(kind);
        for row in 0..5 {
            let y = row as f32;
            let right = layout
                .keys
                .iter()
                .flat_map(|k| k.rects.iter())
                .filter(|r| (r.y - y).abs() < 1e-3)
                .map(|r| r.x + r.w)
                .fold(0.0_f32, f32::max);
            assert!(
                (right - 15.0).abs() < 1e-3,
                "{kind:?} row {row} ends at {right}"
            );
        }
    }

    #[test]
    fn ansi_rows_are_flush() {
        rows_span_fifteen_units(KeyboardKind::Ansi);
    }

    #[test]
    fn iso_rows_are_flush() {
        rows_span_fifteen_units(KeyboardKind::Iso);
    }

    #[test]
    fn side_arrows_extend_the_layout() {
        for style in [ArrowStyle::InvertedT, ArrowStyle::Stacked] {
            let mut layout = build(KeyboardKind::Ansi);
            let before = layout.keys.len();
            layout.add_arrows(style, ArrowPlacement::Side, 0.5);
            assert_eq!(layout.keys.len(), before + 4);
            assert!((layout.width - 18.5).abs() < 1e-3);
        }
        let mut layout = build(KeyboardKind::Ansi);
        layout.add_arrows(ArrowStyle::None, ArrowPlacement::Side, 0.5);
        assert_eq!(layout.width, 15.0);
    }

    #[test]
    fn under_arrows_keep_the_bottom_row_flush() {
        for kind in [KeyboardKind::Ansi, KeyboardKind::Iso] {
            for style in [ArrowStyle::InvertedT, ArrowStyle::Stacked] {
                let mut layout = build(kind);
                layout.add_fn();
                layout.add_arrows(style, ArrowPlacement::Under, 0.5);
                layout.align_bottom();
                assert_eq!(layout.width, 15.0);
                let mut codes: Vec<u16> = layout.keys.iter().map(|k| k.code).collect();
                codes.sort_unstable();
                let n = codes.len();
                codes.dedup();
                assert_eq!(n, codes.len());
                let right = layout
                    .keys
                    .iter()
                    .flat_map(|k| k.rects.iter())
                    .filter(|r| r.y >= 4.0)
                    .map(|r| r.x + r.w)
                    .fold(0.0_f32, f32::max);
                assert!((right - 15.0).abs() < 1e-3);
                let mut bottom: Vec<(f32, f32)> = layout
                    .keys
                    .iter()
                    .flat_map(|k| k.rects.iter())
                    .filter(|r| (r.y - 4.0).abs() < 1e-3)
                    .map(|r| (r.x, r.x + r.w))
                    .collect();
                bottom.sort_by(|a, b| a.0.total_cmp(&b.0));
                for pair in bottom.windows(2) {
                    assert!(pair[0].1 <= pair[1].0 + 1e-3, "{pair:?} overlap");
                }
            }
        }
    }

    #[test]
    fn key_codes_are_unique() {
        for kind in [KeyboardKind::Ansi, KeyboardKind::Iso] {
            let layout = build(kind);
            let mut codes: Vec<u16> = layout.keys.iter().map(|k| k.code).collect();
            codes.sort_unstable();
            let before = codes.len();
            codes.dedup();
            assert_eq!(before, codes.len(), "{kind:?} has duplicate key codes");
        }
    }

    #[test]
    fn overrides_change_finger_and_caption() {
        let mut layout = build(KeyboardKind::Ansi);
        let mut keys = HashMap::new();
        keys.insert(
            "KEY_A".to_string(),
            KeyOverride {
                finger: Some("none".into()),
                ..KeyOverride::default()
            },
        );
        keys.insert(
            "KEY_CAPSLOCK".to_string(),
            KeyOverride {
                caption: Some("Esc".into()),
                ..KeyOverride::default()
            },
        );
        layout.apply_overrides(&keys);
        let a = layout.keys.iter().find(|k| k.code == 30).unwrap();
        assert_eq!(a.finger, None);
        let caps = layout.keys.iter().find(|k| k.code == 58).unwrap();
        assert_eq!(caps.caption.as_deref(), Some("Esc"));
    }

    #[test]
    fn home_row_has_four_fingers_per_hand() {
        let layout = build(KeyboardKind::Ansi);
        for code in [30, 31, 32, 33, 36, 37, 38, 39] {
            assert!(
                layout
                    .keys
                    .iter()
                    .any(|k| k.code == code && k.finger.is_some())
            );
        }
    }
}
