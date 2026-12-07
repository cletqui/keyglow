use crate::keymap::Keymap;
use evdev::KeyCode;
use std::collections::{HashMap, HashSet, VecDeque};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CapKind {
    Key,
    Modifier,
    Combo,
    Text,
}

pub struct Token {
    pub parts: Vec<(String, CapKind)>,
    pub count: u32,
    pub born: Instant,
    pub at: Instant,
    pub composing: bool,
}

pub struct DrawItem {
    pub parts: Vec<(String, CapKind)>,
    pub alpha: f32,
    pub enter: f32,
}

pub struct Strip {
    pub tokens: VecDeque<Token>,
    mods_used: HashMap<u16, bool>,
    compose: bool,
    shortcuts_only: bool,
    space: String,
    symbols: HashMap<String, String>,
    max_keys: usize,
    timeout: Duration,
    fade: Duration,
}

const SHIFT: [u16; 2] = [42, 54];
const CTRL: [u16; 2] = [29, 97];
const ALT: [u16; 1] = [56];
const SUPER: [u16; 2] = [125, 126];
const MODIFIERS: [u16; 9] = [42, 54, 29, 97, 56, 100, 125, 126, 58];
const BACKSPACE: u16 = 14;
const SPACE: u16 = 57;
const CAPSLOCK: u16 = 58;
pub const MEDIA: [u16; 10] = [113, 114, 115, 163, 164, 165, 166, 224, 225, 248];

fn special(code: u16) -> Option<&'static str> {
    Some(match code {
        1 => "Esc",
        14 => "⬅",
        15 => "⇥",
        28 | 96 => "⮐",
        57 => "␣",
        102 => "Home",
        103 => "▲",
        104 => "PgUp",
        105 => "◀",
        106 => "▶",
        107 => "End",
        108 => "▼",
        109 => "PgDn",
        110 => "Ins",
        111 => "Del",
        99 => "PrtSc",
        119 => "Pause",
        127 => "Menu",
        59 => "F1",
        60 => "F2",
        61 => "F3",
        62 => "F4",
        63 => "F5",
        64 => "F6",
        65 => "F7",
        66 => "F8",
        67 => "F9",
        68 => "F10",
        87 => "F11",
        88 => "F12",
        113 => "Mute",
        114 => "Vol-",
        115 => "Vol+",
        163 => "Next",
        164 => "Play",
        165 => "Prev",
        166 => "Stop",
        224 => "Bright-",
        225 => "Bright+",
        248 => "MicMute",
        _ => return None,
    })
}

fn modifier_name(code: u16) -> &'static str {
    match code {
        42 | 54 => "Shift",
        29 | 97 => "Ctrl",
        56 => "Alt",
        100 => "AltGr",
        125 | 126 => "Super",
        _ => "Caps",
    }
}

fn fallback_name(code: u16) -> String {
    let name = format!("{:?}", KeyCode::new(code));
    let short = name.strip_prefix("KEY_").unwrap_or(&name);
    let mut chars = short.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + &chars.as_str().to_lowercase(),
        None => String::new(),
    }
}

fn any(held: &HashSet<u16>, codes: &[u16]) -> bool {
    codes.iter().any(|c| held.contains(c))
}

pub fn is_modifier(code: u16) -> bool {
    MODIFIERS.contains(&code)
}

pub fn base_label(keymap: &Keymap, code: u16) -> String {
    if let Some(s) = special(code) {
        return s.to_string();
    }
    let printed = keymap.current(code);
    if printed.is_empty() {
        fallback_name(code)
    } else {
        printed
    }
}

pub fn combo_modifiers(held: &HashSet<u16>) -> Option<Vec<&'static str>> {
    let ctrl = any(held, &CTRL);
    let alt = any(held, &ALT);
    let sup = any(held, &SUPER);
    if !(ctrl || alt || sup) {
        return None;
    }
    let mut mods = Vec::new();
    if ctrl {
        mods.push("Ctrl");
    }
    if alt {
        mods.push("Alt");
    }
    if sup {
        mods.push("Super");
    }
    if any(held, &SHIFT) {
        mods.push("Shift");
    }
    Some(mods)
}

impl Strip {
    pub fn new(
        compose: bool,
        shortcuts_only: bool,
        space: String,
        symbols: HashMap<String, String>,
        max_keys: usize,
        timeout: Duration,
        fade: Duration,
    ) -> Strip {
        Strip {
            tokens: VecDeque::new(),
            mods_used: HashMap::new(),
            compose,
            shortcuts_only,
            space,
            symbols,
            max_keys: max_keys.max(1),
            timeout,
            fade,
        }
    }

    fn live(&self, token: &Token, now: Instant) -> bool {
        alpha(token, now, self.timeout, self.fade) > 0.0
    }

    pub fn press(&mut self, keymap: &Keymap, held: &HashSet<u16>, code: u16, now: Instant) {
        let escape = code == CAPSLOCK && keymap.is_escape(code);
        if is_modifier(code) && !escape {
            self.mods_used.insert(code, false);
            return;
        }
        for used in self.mods_used.values_mut() {
            *used = true;
        }
        if keymap.is_latch_key(code) {
            return;
        }
        let base = if escape {
            "Esc".to_string()
        } else {
            base_label(keymap, code)
        };
        if let Some(mods) = combo_modifiers(held) {
            let mut label = base;
            if label.chars().count() == 1 {
                label = label.to_uppercase();
            }
            let mut parts: Vec<(String, CapKind)> = mods
                .iter()
                .map(|m| (m.to_string(), CapKind::Modifier))
                .collect();
            parts.push((label, CapKind::Combo));
            self.push_cap(parts, now);
            return;
        }
        if self.shortcuts_only {
            return;
        }
        let printable =
            code == SPACE || (special(code).is_none() && !keymap.current(code).is_empty());
        if self.compose && printable {
            let ch = if code == SPACE { " ".to_string() } else { base };
            self.append_text(&ch, now);
            return;
        }
        if self.compose && code == BACKSPACE && self.erase_text(now) {
            return;
        }
        self.push_cap(vec![(base, CapKind::Key)], now);
    }

    pub fn release(&mut self, code: u16, now: Instant) {
        if !is_modifier(code) {
            return;
        }
        let used = self.mods_used.remove(&code).unwrap_or(true);
        if !used && !self.shortcuts_only {
            self.push_cap(
                vec![(modifier_name(code).to_string(), CapKind::Modifier)],
                now,
            );
        }
    }

    fn push_cap(&mut self, parts: Vec<(String, CapKind)>, now: Instant) {
        if let Some(last) = self.tokens.back_mut() {
            if !last.composing && last.parts == parts {
                last.count += 1;
                last.at = now;
                return;
            }
        }
        self.tokens.push_back(Token {
            parts,
            count: 1,
            born: now,
            at: now,
            composing: false,
        });
        self.trim();
    }

    fn append_text(&mut self, text: &str, now: Instant) {
        let alive = self
            .tokens
            .back()
            .is_some_and(|t| t.composing && self.live(t, now));
        if alive {
            let last = self.tokens.back_mut().unwrap();
            last.parts[0].0.push_str(text);
            last.at = now;
            return;
        }
        self.tokens.push_back(Token {
            parts: vec![(text.to_string(), CapKind::Text)],
            count: 1,
            born: now,
            at: now,
            composing: true,
        });
        self.trim();
    }

    fn erase_text(&mut self, now: Instant) -> bool {
        let alive = self
            .tokens
            .back()
            .is_some_and(|t| t.composing && self.live(t, now));
        if !alive {
            return false;
        }
        let last = self.tokens.back_mut().unwrap();
        last.parts[0].0.pop();
        last.at = now;
        if last.parts[0].0.is_empty() {
            self.tokens.pop_back();
        }
        true
    }

    fn trim(&mut self) {
        while self.tokens.len() > self.max_keys {
            self.tokens.pop_front();
        }
    }

    pub fn prune(&mut self, now: Instant) {
        let (timeout, fade) = (self.timeout, self.fade);
        self.tokens.retain(|t| alpha(t, now, timeout, fade) > 0.0);
    }

    pub fn visible(&self, now: Instant) -> bool {
        self.tokens.iter().any(|t| self.live(t, now))
    }

    pub fn items(&self, now: Instant) -> Vec<DrawItem> {
        self.tokens
            .iter()
            .map(|t| {
                let mut parts = t.parts.clone();
                for (label, kind) in parts.iter_mut() {
                    if matches!(kind, CapKind::Text) {
                        *label = label.replace(' ', &self.space);
                    } else if let Some(symbol) = self.symbols.get(label.as_str()) {
                        *label = symbol.clone();
                    }
                }
                if t.count > 1 {
                    if let Some(last) = parts.last_mut() {
                        last.0 = format!("{} ×{}", last.0, t.count);
                    }
                }
                let age = now.duration_since(t.born).as_secs_f32() / 0.16;
                let enter = 1.0 - (1.0 - age.min(1.0)).powi(3);
                DrawItem {
                    parts,
                    alpha: alpha(t, now, self.timeout, self.fade),
                    enter,
                }
            })
            .collect()
    }
}

pub fn alpha(token: &Token, now: Instant, timeout: Duration, fade: Duration) -> f32 {
    let age = now.duration_since(token.at);
    if age <= timeout {
        1.0
    } else if age >= timeout + fade {
        0.0
    } else {
        1.0 - (age - timeout).as_secs_f32() / fade.as_secs_f32()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::Xkb;

    fn us() -> Option<Keymap> {
        Keymap::new(&Xkb {
            layout: Some("us".into()),
            ..Xkb::default()
        })
        .ok()
    }

    fn strip(compose: bool, shortcuts: bool) -> Strip {
        Strip::new(
            compose,
            shortcuts,
            "␣".into(),
            HashMap::new(),
            8,
            Duration::from_secs(2),
            Duration::from_secs(1),
        )
    }

    fn tap(s: &mut Strip, km: &Keymap, held: &HashSet<u16>, code: u16, now: Instant) {
        s.press(km, held, code, now);
    }

    fn texts(s: &Strip) -> Vec<String> {
        s.tokens
            .iter()
            .map(|t| {
                t.parts
                    .iter()
                    .map(|p| p.0.clone())
                    .collect::<Vec<_>>()
                    .join("|")
            })
            .collect()
    }

    #[test]
    fn typed_characters_merge_into_one_text_token() {
        let Some(km) = us() else { return };
        let mut s = strip(true, false);
        let (now, none) = (Instant::now(), HashSet::new());
        for code in [35, 18, 38, 38, 24] {
            tap(&mut s, &km, &none, code, now);
        }
        tap(&mut s, &km, &none, 57, now);
        tap(&mut s, &km, &none, 17, now);
        assert_eq!(texts(&s), vec!["hello w"]);
    }

    #[test]
    fn space_is_drawn_with_the_configured_symbol() {
        let Some(km) = us() else { return };
        let mut s = strip(true, false);
        let (now, none) = (Instant::now(), HashSet::new());
        tap(&mut s, &km, &none, 35, now);
        tap(&mut s, &km, &none, 57, now);
        tap(&mut s, &km, &none, 23, now);
        assert_eq!(s.items(now)[0].parts[0].0, "h␣i");
    }

    #[test]
    fn symbols_replace_cap_labels() {
        let Some(km) = us() else { return };
        let symbols = HashMap::from([("⮐".to_string(), "X".to_string())]);
        let mut s = Strip::new(
            true,
            false,
            "␣".into(),
            symbols,
            8,
            Duration::from_secs(2),
            Duration::from_secs(1),
        );
        let (now, none) = (Instant::now(), HashSet::new());
        tap(&mut s, &km, &none, 28, now);
        assert_eq!(s.items(now)[0].parts[0].0, "X");
    }

    #[test]
    fn media_keys_get_their_own_cap() {
        let Some(km) = us() else { return };
        let mut s = strip(true, false);
        let (now, none) = (Instant::now(), HashSet::new());
        tap(&mut s, &km, &none, 30, now);
        tap(&mut s, &km, &none, 115, now);
        tap(&mut s, &km, &none, 30, now);
        assert_eq!(texts(&s), vec!["a", "Vol+", "a"]);
    }

    #[test]
    fn caps_remapped_to_escape_shows_esc() {
        let Ok(km) = Keymap::new(&Xkb {
            layout: Some("us".into()),
            options: Some("caps:escape".into()),
            ..Xkb::default()
        }) else {
            return;
        };
        let mut s = strip(true, false);
        let (now, none) = (Instant::now(), HashSet::new());
        tap(&mut s, &km, &none, CAPSLOCK, now);
        assert_eq!(texts(&s), vec!["Esc"]);
    }

    #[test]
    fn backspace_edits_the_text_then_shows_a_cap_when_empty() {
        let Some(km) = us() else { return };
        let mut s = strip(true, false);
        let (now, none) = (Instant::now(), HashSet::new());
        tap(&mut s, &km, &none, 30, now);
        tap(&mut s, &km, &none, 48, now);
        tap(&mut s, &km, &none, BACKSPACE, now);
        assert_eq!(texts(&s), vec!["a"]);
        tap(&mut s, &km, &none, BACKSPACE, now);
        assert!(s.tokens.is_empty());
        tap(&mut s, &km, &none, BACKSPACE, now);
        assert_eq!(texts(&s), vec!["⬅"]);
    }

    #[test]
    fn enter_ends_the_text_token() {
        let Some(km) = us() else { return };
        let mut s = strip(true, false);
        let (now, none) = (Instant::now(), HashSet::new());
        tap(&mut s, &km, &none, 30, now);
        tap(&mut s, &km, &none, 28, now);
        tap(&mut s, &km, &none, 48, now);
        assert_eq!(texts(&s), vec!["a", "⮐", "b"]);
    }

    #[test]
    fn combos_are_separate_caps_in_a_fixed_order() {
        let Some(km) = us() else { return };
        let mut s = strip(true, false);
        let now = Instant::now();
        let held: HashSet<u16> = [29, 56, 42].into_iter().collect();
        tap(&mut s, &km, &held, 46, now);
        assert_eq!(texts(&s), vec!["Ctrl|Alt|Shift|C"]);
        assert_eq!(s.tokens[0].parts.last().unwrap().1, CapKind::Combo);
    }

    #[test]
    fn a_lone_modifier_tap_becomes_a_cap_but_not_when_used() {
        let Some(km) = us() else { return };
        let mut s = strip(true, false);
        let now = Instant::now();
        s.press(&km, &HashSet::new(), 125, now);
        s.release(125, now);
        assert_eq!(texts(&s), vec!["Super"]);
        let mut s = strip(true, false);
        s.press(&km, &HashSet::new(), 42, now);
        s.press(&km, &[42].into_iter().collect(), 30, now);
        s.release(42, now);
        assert_eq!(texts(&s), vec!["a"]);
    }

    #[test]
    fn shortcuts_filter_hides_plain_typing() {
        let Some(km) = us() else { return };
        let mut s = strip(true, true);
        let now = Instant::now();
        tap(&mut s, &km, &HashSet::new(), 30, now);
        assert!(s.tokens.is_empty());
        tap(&mut s, &km, &[29].into_iter().collect(), 30, now);
        assert_eq!(texts(&s), vec!["Ctrl|A"]);
    }

    #[test]
    fn repeated_caps_collapse() {
        let Some(km) = us() else { return };
        let mut s = strip(false, false);
        let (now, none) = (Instant::now(), HashSet::new());
        tap(&mut s, &km, &none, 28, now);
        tap(&mut s, &km, &none, 28, now);
        assert_eq!(s.tokens.len(), 1);
        assert_eq!(s.items(now)[0].parts[0].0, "⮐ ×2");
    }

    #[test]
    fn alpha_holds_then_fades() {
        let now = Instant::now();
        let token = Token {
            parts: vec![("a".into(), CapKind::Key)],
            count: 1,
            born: now,
            at: now,
            composing: false,
        };
        let (timeout, fade) = (Duration::from_secs(2), Duration::from_secs(1));
        assert_eq!(
            alpha(&token, now + Duration::from_secs(1), timeout, fade),
            1.0
        );
        let half = alpha(&token, now + Duration::from_millis(2500), timeout, fade);
        assert!((half - 0.5).abs() < 0.01);
        assert_eq!(
            alpha(&token, now + Duration::from_secs(4), timeout, fade),
            0.0
        );
    }
}
