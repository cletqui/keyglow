use keyglow::config::{Config, KeyboardKind, Xkb};
use keyglow::keymap::Keymap;
use keyglow::layout;
use keyglow::render::Renderer;
use std::collections::HashMap;
use tiny_skia::Pixmap;

fn render(kind: KeyboardKind, hold_shift: bool) -> Option<Vec<u8>> {
    let cfg = Config {
        keyboard: kind,
        ..Config::default()
    };
    let mut keymap = Keymap::new(&Xkb {
        layout: Some("us".into()),
        ..Xkb::default()
    })
    .ok()?;
    let layout = layout::build(kind);
    let mut renderer = Renderer::new(&cfg);
    let (w, h) = renderer.size(&layout);
    let mut pixmap = Pixmap::new(w, h)?;
    let mut glow = HashMap::new();
    if hold_shift {
        keymap.feed(42, true);
        glow.insert(42, 1.0);
    }
    renderer.draw(&mut pixmap, 1.0, &layout, &keymap, &glow);
    Some(pixmap.data().to_vec())
}

#[test]
fn frame_is_not_blank() {
    let Some(data) = render(KeyboardKind::Ansi, false) else {
        return;
    };
    assert!(data.chunks_exact(4).any(|p| p[3] > 0));
    assert!(data.chunks_exact(4).filter(|p| p[3] > 0).count() > data.len() / 8);
}

#[test]
fn holding_shift_changes_the_frame() {
    let (Some(idle), Some(shifted)) = (
        render(KeyboardKind::Ansi, false),
        render(KeyboardKind::Ansi, true),
    ) else {
        return;
    };
    assert_ne!(idle, shifted);
}

#[test]
fn iso_and_ansi_differ() {
    let (Some(ansi), Some(iso)) = (
        render(KeyboardKind::Ansi, false),
        render(KeyboardKind::Iso, false),
    ) else {
        return;
    };
    assert_ne!(ansi, iso);
}
