use crate::config::{KeyOverride, KeyboardKind};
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
    r0.push((14, 2.0, Some("Bksp")));
    push_row(&mut keys, 0.0, &r0);

    let mut r1: Vec<Item> = vec![(15, 1.5, Some("Tab"))];
    r1.extend(plain(16..=27));
    let mut r2: Vec<Item> = vec![(58, 1.75, Some("Caps"))];
    r2.extend(plain(30..=40));
    let mut r3: Vec<Item> = Vec::new();

    match kind {
        KeyboardKind::Ansi => {
            r1.push((43, 1.5, None));
            r2.push((28, 2.25, Some("Enter")));
            r3.push((42, 2.25, Some("Shift")));
        }
        KeyboardKind::Iso => {
            r2.push((43, 1.0, None));
            r3.push((42, 1.25, Some("Shift")));
            r3.push((86, 1.0, None));
        }
    }
    r3.extend(plain(44..=53));
    r3.push((54, 2.75, Some("Shift")));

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
            caption: Some("Enter".into()),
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
        (127, 1.25, Some("Menu")),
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
