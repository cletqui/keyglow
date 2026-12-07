use anyhow::{Result, anyhow, bail};
use std::ffi::{CStr, CString, c_char};
use std::ptr;
use xkbcommon_dl::{
    XkbCommon, xkb_context, xkb_context_flags, xkb_key_direction, xkb_keymap,
    xkb_keymap_compile_flags, xkb_rule_names, xkb_state, xkb_state_component, xkbcommon_option,
};

use crate::config::Xkb;

pub struct Keymap {
    xkb: &'static XkbCommon,
    ctx: *mut xkb_context,
    map: *mut xkb_keymap,
    state: *mut xkb_state,
}

fn cstring(value: &Option<String>) -> Result<Option<CString>> {
    value
        .as_deref()
        .filter(|s| !s.is_empty())
        .map(|s| Ok(CString::new(s)?))
        .transpose()
}

fn raw(value: &Option<CString>) -> *const c_char {
    value.as_ref().map_or(ptr::null(), |c| c.as_ptr())
}

const DEAD: &[(&str, &str)] = &[
    ("dead_grave", "`"),
    ("dead_acute", "´"),
    ("dead_circumflex", "^"),
    ("dead_tilde", "~"),
    ("dead_macron", "¯"),
    ("dead_breve", "˘"),
    ("dead_abovedot", "˙"),
    ("dead_diaeresis", "¨"),
    ("dead_abovering", "˚"),
    ("dead_doubleacute", "˝"),
    ("dead_caron", "ˇ"),
    ("dead_cedilla", "¸"),
    ("dead_ogonek", "˛"),
    ("dead_belowcomma", ","),
    ("dead_stroke", "/"),
    ("dead_currency", "¤"),
    ("dead_greek", "µ"),
    ("dead_horn", "ʼ"),
    ("dead_hook", "̉"),
    ("dead_belowdot", "."),
    ("dead_invertedbreve", "̑"),
];

impl Keymap {
    pub fn new(names: &Xkb) -> Result<Keymap> {
        let xkb =
            xkbcommon_option().ok_or_else(|| anyhow!("libxkbcommon.so.0 could not be loaded"))?;
        let rules = cstring(&names.rules)?;
        let model = cstring(&names.model)?;
        let layout = cstring(&names.layout)?;
        let variant = cstring(&names.variant)?;
        let options = cstring(&names.options)?;
        let rmlvo = xkb_rule_names {
            rules: raw(&rules),
            model: raw(&model),
            layout: raw(&layout),
            variant: raw(&variant),
            options: raw(&options),
        };
        unsafe {
            let ctx = (xkb.xkb_context_new)(xkb_context_flags::XKB_CONTEXT_NO_FLAGS);
            if ctx.is_null() {
                bail!("xkb_context_new failed");
            }
            let map = (xkb.xkb_keymap_new_from_names)(
                ctx,
                &rmlvo,
                xkb_keymap_compile_flags::XKB_KEYMAP_COMPILE_NO_FLAGS,
            );
            if map.is_null() {
                bail!("could not compile an xkb keymap from the given layout/variant/options");
            }
            let state = (xkb.xkb_state_new)(map);
            if state.is_null() {
                bail!("xkb_state_new failed");
            }
            Ok(Keymap {
                xkb,
                ctx,
                map,
                state,
            })
        }
    }

    fn keycode(code: u16) -> u32 {
        code as u32 + 8
    }

    pub fn feed(&mut self, code: u16, down: bool) {
        let dir = if down {
            xkb_key_direction::XKB_KEY_DOWN
        } else {
            xkb_key_direction::XKB_KEY_UP
        };
        unsafe {
            (self.xkb.xkb_state_update_key)(self.state, Self::keycode(code), dir);
        }
    }

    fn sym_name(&self, sym: u32) -> String {
        let mut buf = [0 as c_char; 64];
        unsafe {
            let n = (self.xkb.xkb_keysym_get_name)(sym, buf.as_mut_ptr(), buf.len());
            if n <= 0 {
                return String::new();
            }
            CStr::from_ptr(buf.as_ptr()).to_string_lossy().into_owned()
        }
    }

    fn sym_label(&self, sym: u32) -> String {
        if sym == 0 {
            return String::new();
        }
        let name = self.sym_name(sym);
        if name.starts_with("ISO_Level") && name.ends_with("Latch") {
            return "★".into();
        }
        if let Some((_, glyph)) = DEAD.iter().find(|(n, _)| *n == name) {
            return (*glyph).into();
        }
        let cp = unsafe { (self.xkb.xkb_keysym_to_utf32)(sym) };
        match char::from_u32(cp) {
            Some(c) if cp != 0 && !c.is_control() => c.to_string(),
            _ => String::new(),
        }
    }

    pub fn current(&self, code: u16) -> String {
        let sym = unsafe { (self.xkb.xkb_state_key_get_one_sym)(self.state, Self::keycode(code)) };
        self.sym_label(sym)
    }

    pub fn is_escape(&self, code: u16) -> bool {
        let sym = unsafe { (self.xkb.xkb_state_key_get_one_sym)(self.state, Self::keycode(code)) };
        sym != 0 && self.sym_name(sym) == "Escape"
    }

    fn group_of(&self, code: u16) -> u32 {
        let g = unsafe { (self.xkb.xkb_state_key_get_layout)(self.state, Self::keycode(code)) };
        if g == u32::MAX { 0 } else { g }
    }

    pub fn level(&self, code: u16, level: u32) -> String {
        let kc = Self::keycode(code);
        let group = self.group_of(code);
        unsafe {
            let levels = (self.xkb.xkb_keymap_num_levels_for_key)(self.map, kc, group);
            if level >= levels {
                return String::new();
            }
            let mut syms: *const u32 = ptr::null();
            let n =
                (self.xkb.xkb_keymap_key_get_syms_by_level)(self.map, kc, group, level, &mut syms);
            if n < 1 || syms.is_null() {
                return String::new();
            }
            self.sym_label(*syms)
        }
    }

    pub fn is_latch_key(&self, code: u16) -> bool {
        let kc = Self::keycode(code);
        let group = self.group_of(code);
        unsafe {
            let mut syms: *const u32 = ptr::null();
            let n = (self.xkb.xkb_keymap_key_get_syms_by_level)(self.map, kc, group, 0, &mut syms);
            if n < 1 || syms.is_null() {
                return false;
            }
            let name = self.sym_name(*syms);
            name.starts_with("ISO_") && name.ends_with("Latch")
        }
    }

    pub fn set_group(&mut self, group: u32) {
        unsafe {
            let depressed = (self.xkb.xkb_state_serialize_mods)(
                self.state,
                xkb_state_component::XKB_STATE_MODS_DEPRESSED,
            );
            let latched = (self.xkb.xkb_state_serialize_mods)(
                self.state,
                xkb_state_component::XKB_STATE_MODS_LATCHED,
            );
            let locked = (self.xkb.xkb_state_serialize_mods)(
                self.state,
                xkb_state_component::XKB_STATE_MODS_LOCKED,
            );
            (self.xkb.xkb_state_update_mask)(self.state, depressed, latched, locked, 0, 0, group);
        }
    }

    pub fn latched(&self) -> bool {
        unsafe {
            (self.xkb.xkb_state_serialize_mods)(
                self.state,
                xkb_state_component::XKB_STATE_MODS_LATCHED,
            ) != 0
        }
    }
}

impl Drop for Keymap {
    fn drop(&mut self) {
        unsafe {
            (self.xkb.xkb_state_unref)(self.state);
            (self.xkb.xkb_keymap_unref)(self.map);
            (self.xkb.xkb_context_unref)(self.ctx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY_A: u16 = 30;
    const KEY_LEFTSHIFT: u16 = 42;

    fn us() -> Option<Keymap> {
        Keymap::new(&Xkb {
            layout: Some("us".into()),
            ..Xkb::default()
        })
        .ok()
    }

    #[test]
    fn levels_follow_the_keymap() {
        let Some(km) = us() else { return };
        assert_eq!(km.level(KEY_A, 0), "a");
        assert_eq!(km.level(KEY_A, 1), "A");
        assert_eq!(km.level(KEY_A, 9), "");
    }

    #[test]
    fn shift_changes_the_current_symbol() {
        let Some(mut km) = us() else { return };
        assert_eq!(km.current(KEY_A), "a");
        km.feed(KEY_LEFTSHIFT, true);
        assert_eq!(km.current(KEY_A), "A");
        km.feed(KEY_LEFTSHIFT, false);
        assert_eq!(km.current(KEY_A), "a");
    }

    #[test]
    fn unknown_layout_is_an_error() {
        let bad = Xkb {
            layout: Some("definitely-not-a-layout".into()),
            ..Xkb::default()
        };
        assert!(Keymap::new(&bad).is_err());
    }

    #[test]
    fn set_group_switches_layout() {
        let names = Xkb {
            layout: Some("us,fr".into()),
            ..Xkb::default()
        };
        let Ok(mut km) = Keymap::new(&names) else {
            return;
        };
        assert_eq!(km.level(16, 0), "q");
        km.set_group(1);
        assert_eq!(km.level(16, 0), "a");
        km.set_group(0);
        assert_eq!(km.level(16, 0), "q");
    }
}
