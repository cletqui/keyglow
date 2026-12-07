use anyhow::{Context, Result, anyhow};
use evdev::{Device, EventType, KeyCode};
use inotify::{Inotify, WatchMask};
use smithay_client_toolkit::{
    compositor::{CompositorHandler, CompositorState, Region},
    delegate_registry,
    output::{OutputHandler, OutputState},
    reexports::{
        calloop::{
            EventLoop, Interest, LoopHandle, Mode, PostAction,
            generic::Generic,
            signals::{Signal, Signals},
            timer::{TimeoutAction, Timer},
        },
        calloop_wayland_source::WaylandSource,
        client::{
            Connection, QueueHandle,
            globals::registry_queue_init,
            protocol::{wl_output, wl_pointer, wl_seat, wl_shm, wl_surface},
        },
    },
    registry::{ProvidesRegistryState, RegistryState},
    registry_handlers,
    seat::{
        Capability, SeatHandler, SeatState,
        pointer::{PointerEvent, PointerEventKind, PointerHandler},
    },
    shell::{
        WaylandSurface,
        wlr_layer::{
            Anchor, KeyboardInteractivity, Layer, LayerShell, LayerShellHandler, LayerSurface,
            LayerSurfaceConfigure,
        },
    },
    shm::{Shm, ShmHandler, slot::SlotPool},
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use tiny_skia::Pixmap;

use crate::config::{Config, Mode as KeyMode, Window};
use crate::keymap::Keymap;
use crate::layout::Layout;
use crate::render::Renderer;
use crate::strip::{MEDIA, Strip};

struct App {
    registry_state: RegistryState,
    output_state: OutputState,
    seat_state: SeatState,
    pointer: Option<wl_pointer::WlPointer>,
    hovered: bool,
    dimmed: bool,
    mode: KeyMode,
    strip: Strip,
    shm: Shm,
    layer: Option<LayerSurface>,
    pool: SlotPool,
    compositor: CompositorState,
    layer_shell: LayerShell,
    qh: QueueHandle<App>,
    win: Window,
    size: (u32, u32),
    current_output: Option<String>,
    wanted_output: Option<String>,
    follow_focus: bool,
    configured: bool,
    scale: i32,
    exit: bool,
    dirty: bool,
    keymap: Keymap,
    layout: Layout,
    renderer: Renderer,
    held: HashSet<u16>,
    released: HashMap<u16, Instant>,
    fade: Duration,
    handle: LoopHandle<'static, App>,
    timer_armed: bool,
    opened: HashSet<PathBuf>,
}

fn anchor_from(s: &str) -> Anchor {
    let mut a = Anchor::empty();
    for part in s.split('-') {
        match part {
            "top" => a |= Anchor::TOP,
            "bottom" => a |= Anchor::BOTTOM,
            "left" => a |= Anchor::LEFT,
            "right" => a |= Anchor::RIGHT,
            _ => {}
        }
    }
    a
}

fn layer_from(s: &str) -> Layer {
    match s {
        "background" => Layer::Background,
        "bottom" => Layer::Bottom,
        "top" => Layer::Top,
        _ => Layer::Overlay,
    }
}

impl App {
    fn on_key(&mut self, code: u16, value: i32) {
        match value {
            1 => {
                self.record(code);
                self.keymap.feed(code, true);
                self.held.insert(code);
                self.released.remove(&code);
            }
            2 => {
                self.record(code);
                self.dirty = true;
                return;
            }
            0 => {
                self.keymap.feed(code, false);
                if self.mode == KeyMode::Text {
                    self.strip.release(code, Instant::now());
                }
                self.held.remove(&code);
                self.released.insert(code, Instant::now());
            }
            _ => return,
        }
        self.dirty = true;
    }

    fn glows(&self) -> HashMap<u16, f32> {
        let now = Instant::now();
        let mut map = HashMap::new();
        for code in &self.held {
            map.insert(*code, 1.0);
        }
        for (code, at) in &self.released {
            let t = now.duration_since(*at).as_secs_f32() / self.fade.as_secs_f32();
            if t < 1.0 {
                map.insert(*code, 1.0 - t);
            }
        }
        map
    }

    fn record(&mut self, code: u16) {
        if self.mode == KeyMode::Text {
            self.strip
                .press(&self.keymap, &self.held, code, Instant::now());
        }
    }

    fn fading(&self) -> bool {
        let now = Instant::now();
        if self.mode == KeyMode::Text {
            return self.strip.visible(now);
        }
        self.released
            .values()
            .any(|at| now.duration_since(*at) < self.fade)
    }

    fn find_output(&self, name: &str) -> Option<wl_output::WlOutput> {
        self.output_state.outputs().find(|o| {
            self.output_state
                .info(o)
                .is_some_and(|i| i.name.as_deref() == Some(name))
        })
    }

    fn sync_output(&mut self) {
        let found = self
            .wanted_output
            .as_deref()
            .and_then(|n| self.find_output(n));
        let target = found.as_ref().and(self.wanted_output.clone());
        if self.layer.is_some() && target == self.current_output {
            return;
        }
        self.layer = None;
        self.configured = false;
        self.current_output = target;
        let surface = self.compositor.create_surface(&self.qh);
        let layer = self.layer_shell.create_layer_surface(
            &self.qh,
            surface,
            layer_from(&self.win.layer),
            Some("keyglow"),
            found.as_ref(),
        );
        layer.set_anchor(anchor_from(&self.win.anchor));
        layer.set_keyboard_interactivity(KeyboardInteractivity::None);
        layer.set_size(self.size.0, self.size.1);
        let m = self.win.margin;
        layer.set_margin(m, m, m, m);
        layer.set_exclusive_zone(-1);
        if !self.win.hover_fade {
            if let Ok(region) = Region::new(&self.compositor) {
                layer
                    .wl_surface()
                    .set_input_region(Some(region.wl_region()));
            }
        }
        self.hovered = false;
        layer.commit();
        self.layer = Some(layer);
        self.dirty = true;
    }

    fn refresh(&mut self) {
        self.sync_output();
        if self.dirty {
            self.draw();
        }
        if self.fading() && !self.timer_armed {
            self.arm();
        }
    }

    fn arm(&mut self) {
        self.timer_armed = true;
        let step = Duration::from_millis(16);
        let armed =
            self.handle
                .insert_source(Timer::from_duration(step), move |_, _, app: &mut App| {
                    app.draw();
                    if app.fading() {
                        TimeoutAction::ToDuration(step)
                    } else {
                        app.timer_armed = false;
                        TimeoutAction::Drop
                    }
                });
        if armed.is_err() {
            self.timer_armed = false;
        }
    }

    fn attach(&mut self, path: PathBuf, device: Device) -> Result<()> {
        device.set_nonblocking(true)?;
        self.opened.insert(path.clone());
        self.handle
            .insert_source(
                Generic::new(device, Interest::READ, Mode::Level),
                move |_, dev, app: &mut App| {
                    let device = unsafe { dev.get_mut() };
                    match device.fetch_events() {
                        Ok(events) => {
                            for ev in events {
                                if ev.event_type() == EventType::KEY {
                                    app.on_key(ev.code(), ev.value());
                                }
                            }
                            Ok(PostAction::Continue)
                        }
                        Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                            Ok(PostAction::Continue)
                        }
                        Err(_) => {
                            app.opened.remove(&path);
                            Ok(PostAction::Remove)
                        }
                    }
                },
            )
            .map_err(|e| anyhow!("input source: {e}"))?;
        Ok(())
    }

    fn scan(&mut self) {
        for (path, device) in keyboards(self.mode == KeyMode::Text) {
            if !self.opened.contains(&path) {
                let _ = self.attach(path, device);
            }
        }
    }

    fn draw(&mut self) {
        if !self.configured {
            return;
        }
        let now = Instant::now();
        let fade = self.fade;
        self.released.retain(|_, at| now.duration_since(*at) < fade);
        let scale = self.scale.max(1);
        let (lw, lh) = if self.mode == KeyMode::Text {
            self.renderer.strip_dimensions()
        } else {
            self.renderer.size(&self.layout)
        };
        let (pw, ph) = (lw * scale as u32, lh * scale as u32);
        let Some(mut pixmap) = Pixmap::new(pw, ph) else {
            return;
        };
        if self.mode == KeyMode::Text {
            self.strip.prune(now);
            let items = self.strip.items(now);
            self.renderer.draw_strip(&mut pixmap, scale as f32, &items);
        } else {
            let glow = self.glows();
            self.renderer
                .draw(&mut pixmap, scale as f32, &self.layout, &self.keymap, &glow);
        }
        if self.hovered || self.dimmed {
            let k = self.win.dim_opacity.clamp(0.0, 1.0);
            for byte in pixmap.data_mut() {
                *byte = (*byte as f32 * k) as u8;
            }
        }

        let stride = pw as i32 * 4;
        let Ok((buffer, canvas)) =
            self.pool
                .create_buffer(pw as i32, ph as i32, stride, wl_shm::Format::Argb8888)
        else {
            return;
        };
        for (dst, src) in canvas
            .chunks_exact_mut(4)
            .zip(pixmap.data().chunks_exact(4))
        {
            dst[0] = src[2];
            dst[1] = src[1];
            dst[2] = src[0];
            dst[3] = src[3];
        }
        let Some(layer) = &self.layer else { return };
        let surface = layer.wl_surface();
        surface.set_buffer_scale(scale);
        surface.damage_buffer(0, 0, pw as i32, ph as i32);
        if buffer.attach_to(surface).is_ok() {
            layer.commit();
        }
        self.dirty = false;
    }
}

impl CompositorHandler for App {
    fn scale_factor_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        new_factor: i32,
    ) {
        self.scale = new_factor.max(1);
        self.dirty = true;
    }

    fn transform_changed(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: wl_output::Transform,
    ) {
    }

    fn frame(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &wl_surface::WlSurface, _: u32) {}

    fn surface_enter(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }

    fn surface_leave(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_surface::WlSurface,
        _: &wl_output::WlOutput,
    ) {
    }
}

impl OutputHandler for App {
    fn output_state(&mut self) -> &mut OutputState {
        &mut self.output_state
    }
    fn new_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {
        self.dirty = true;
    }
    fn update_output(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
    fn output_destroyed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_output::WlOutput) {}
}

impl LayerShellHandler for App {
    fn closed(&mut self, _: &Connection, _: &QueueHandle<Self>, _: &LayerSurface) {
        self.exit = true;
    }

    fn configure(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &LayerSurface,
        _: LayerSurfaceConfigure,
        _: u32,
    ) {
        self.configured = true;
        self.dirty = true;
    }
}

impl SeatHandler for App {
    fn seat_state(&mut self) -> &mut SeatState {
        &mut self.seat_state
    }

    fn new_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}

    fn new_capability(
        &mut self,
        _: &Connection,
        qh: &QueueHandle<Self>,
        seat: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer && self.win.hover_fade && self.pointer.is_none() {
            self.pointer = self.seat_state.get_pointer(qh, &seat).ok();
        }
    }

    fn remove_capability(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: wl_seat::WlSeat,
        capability: Capability,
    ) {
        if capability == Capability::Pointer {
            if let Some(pointer) = self.pointer.take() {
                pointer.release();
            }
            self.hovered = false;
            self.dirty = true;
        }
    }

    fn remove_seat(&mut self, _: &Connection, _: &QueueHandle<Self>, _: wl_seat::WlSeat) {}
}

impl PointerHandler for App {
    fn pointer_frame(
        &mut self,
        _: &Connection,
        _: &QueueHandle<Self>,
        _: &wl_pointer::WlPointer,
        events: &[PointerEvent],
    ) {
        let Some(layer) = &self.layer else { return };
        for event in events {
            if &event.surface != layer.wl_surface() {
                continue;
            }
            let now = match event.kind {
                PointerEventKind::Enter { .. } => true,
                PointerEventKind::Leave { .. } => false,
                _ => continue,
            };
            if now != self.hovered {
                self.hovered = now;
                self.dirty = true;
            }
        }
    }
}

impl ShmHandler for App {
    fn shm_state(&mut self) -> &mut Shm {
        &mut self.shm
    }
}

delegate_registry!(App);

impl ProvidesRegistryState for App {
    fn registry(&mut self) -> &mut RegistryState {
        &mut self.registry_state
    }
    registry_handlers![OutputState, SeatState];
}

smithay_client_toolkit::delegate_dispatch2!(App);

fn keyboards(media: bool) -> Vec<(PathBuf, Device)> {
    evdev::enumerate()
        .filter(|(_, d)| {
            d.supported_events().contains(EventType::KEY)
                && d.supported_keys().is_some_and(|k| {
                    (k.contains(KeyCode::KEY_A)
                        && k.contains(KeyCode::KEY_SPACE)
                        && k.contains(KeyCode::KEY_ENTER))
                        || (media && MEDIA.iter().any(|&c| k.contains(KeyCode::new(c))))
                })
        })
        .collect()
}

pub fn run(cfg: Config, keymap: Keymap, layout: Layout, config_path: PathBuf) -> Result<()> {
    let devices = keyboards(cfg.mode == KeyMode::Text);
    if devices.is_empty() {
        return Err(anyhow!(
            "no readable keyboard in /dev/input (are you in the `input` group?)"
        ));
    }

    let conn = Connection::connect_to_env().context("cannot connect to the Wayland compositor")?;
    let (globals, mut event_queue) = registry_queue_init(&conn)?;
    let qh = event_queue.handle();

    let compositor = CompositorState::bind(&globals, &qh).context("wl_compositor missing")?;
    let layer_shell =
        LayerShell::bind(&globals, &qh).context("compositor does not support wlr-layer-shell")?;
    let shm = Shm::bind(&globals, &qh).context("wl_shm missing")?;

    let renderer = Renderer::new(&cfg);
    let size = if cfg.mode == KeyMode::Text {
        renderer.strip_dimensions()
    } else {
        renderer.size(&layout)
    };
    let pool = SlotPool::new((size.0 * size.1 * 4 * 4) as usize, &shm).context("shm pool")?;

    let mut event_loop: EventLoop<'static, App> = EventLoop::try_new()?;
    let handle = event_loop.handle();

    let follow_focus = cfg.window.output.as_deref() == Some("focused");
    let wanted_output = if follow_focus {
        crate::niri::focused_output()
    } else {
        cfg.window.output.clone()
    };

    let mut app = App {
        registry_state: RegistryState::new(&globals),
        output_state: OutputState::new(&globals, &qh),
        seat_state: SeatState::new(&globals, &qh),
        pointer: None,
        hovered: false,
        dimmed: false,
        mode: cfg.mode,
        strip: new_strip(&cfg),
        shm,
        layer: None,
        pool,
        compositor,
        layer_shell,
        qh: qh.clone(),
        win: if cfg.mode == KeyMode::Text {
            Window {
                anchor: cfg.text.anchor.clone(),
                margin: cfg.text.margin,
                ..cfg.window.clone()
            }
        } else {
            cfg.window.clone()
        },
        size,
        current_output: None,
        wanted_output,
        follow_focus,
        configured: false,
        scale: 1,
        exit: false,
        dirty: false,
        keymap,
        layout,
        renderer,
        held: HashSet::new(),
        released: HashMap::new(),
        fade: Duration::from_millis(cfg.style.fade_ms.max(1)),
        handle: handle.clone(),
        timer_armed: false,
        opened: HashSet::new(),
    };

    event_queue.roundtrip(&mut app)?;
    event_queue.roundtrip(&mut app)?;
    app.sync_output();

    WaylandSource::new(conn, event_queue)
        .insert(handle.clone())
        .map_err(|e| anyhow!("wayland source: {e}"))?;

    for (path, device) in devices {
        app.attach(path, device)?;
    }

    if let Ok(inotify) = Inotify::init() {
        if inotify
            .watches()
            .add("/dev/input", WatchMask::CREATE)
            .is_ok()
        {
            let rescan = handle.clone();
            handle
                .insert_source(
                    Generic::new(inotify, Interest::READ, Mode::Level),
                    move |_, ino, _: &mut App| {
                        let mut buf = [0u8; 1024];
                        let inotify = unsafe { ino.get_mut() };
                        while inotify
                            .read_events(&mut buf)
                            .map(|mut e| e.next().is_some())
                            .unwrap_or(false)
                        {}
                        let _ = rescan.insert_source(
                            Timer::from_duration(Duration::from_millis(400)),
                            |_, _, app: &mut App| {
                                app.scan();
                                TimeoutAction::Drop
                            },
                        );
                        Ok(PostAction::Continue)
                    },
                )
                .map_err(|e| anyhow!("inotify source: {e}"))?;
        }
    }

    watch_config(&handle, config_path)?;

    handle
        .insert_source(
            Signals::new(&[Signal::SIGUSR1]).map_err(|e| anyhow!("signals: {e}"))?,
            |_, _, app: &mut App| {
                app.dimmed = !app.dimmed;
                app.dirty = true;
            },
        )
        .map_err(|e| anyhow!("signal source: {e}"))?;

    if let Some(follower) = crate::niri::connect() {
        let mut pending = follower.pending;
        handle
            .insert_source(
                Generic::new(follower.stream, Interest::READ, Mode::Level),
                move |_, stream, app: &mut App| {
                    use std::io::Read;
                    let stream = unsafe { stream.get_mut() };
                    let mut buf = [0u8; 4096];
                    loop {
                        match stream.read(&mut buf) {
                            Ok(0) => return Ok(PostAction::Remove),
                            Ok(n) => pending.extend_from_slice(&buf[..n]),
                            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => break,
                            Err(_) => return Ok(PostAction::Remove),
                        }
                    }
                    for line in crate::niri::drain_lines(&mut pending) {
                        if app.follow_focus && crate::niri::is_focus_event(&line) {
                            if let Some(name) = crate::niri::focused_output() {
                                app.wanted_output = Some(name);
                            }
                        }
                        if let Some(idx) = crate::niri::layout_index(&line) {
                            app.keymap.set_group(idx);
                            app.dirty = true;
                        }
                    }
                    Ok(PostAction::Continue)
                },
            )
            .map_err(|e| anyhow!("niri source: {e}"))?;
    }

    while !app.exit {
        event_loop.dispatch(None, &mut app)?;
        app.refresh();
    }
    Ok(())
}

fn reload(path: &std::path::Path, mode: KeyMode) {
    if let Err(e) = Config::load(Some(path)) {
        eprintln!("keyglow: config not reloaded: {e}");
        return;
    }
    use std::os::unix::process::CommandExt;
    let exe = std::env::current_exe().unwrap_or_default();
    let exe = match exe.to_str().and_then(|s| s.strip_suffix(" (deleted)")) {
        Some(clean) => PathBuf::from(clean),
        None => exe,
    };
    let name = if mode == KeyMode::Text {
        "text"
    } else {
        "keyboard"
    };
    let err = std::process::Command::new(exe)
        .args(std::env::args_os().skip(1))
        .env("KEYGLOW_RELOAD", name)
        .exec();
    eprintln!("keyglow: reload failed: {err}");
}

fn watch_config(handle: &LoopHandle<'static, App>, path: PathBuf) -> Result<()> {
    let (Some(dir), Some(file)) = (path.parent(), path.file_name().map(|f| f.to_owned())) else {
        return Ok(());
    };
    let Ok(inotify) = Inotify::init() else {
        return Ok(());
    };
    let mask = WatchMask::CLOSE_WRITE | WatchMask::MOVED_TO | WatchMask::CREATE;
    if inotify.watches().add(dir, mask).is_err() {
        return Ok(());
    }
    let timers = handle.clone();
    handle
        .insert_source(
            Generic::new(inotify, Interest::READ, Mode::Level),
            move |_, ino, _: &mut App| {
                let mut buf = [0u8; 1024];
                let inotify = unsafe { ino.get_mut() };
                let mut hit = false;
                while let Ok(events) = inotify.read_events(&mut buf) {
                    let mut any = false;
                    for event in events {
                        any = true;
                        hit |= event.name == Some(file.as_os_str());
                    }
                    if !any {
                        break;
                    }
                }
                if hit {
                    let path = path.clone();
                    let _ = timers.insert_source(
                        Timer::from_duration(Duration::from_millis(250)),
                        move |_, _, app: &mut App| {
                            reload(&path, app.mode);
                            TimeoutAction::Drop
                        },
                    );
                }
                Ok(PostAction::Continue)
            },
        )
        .map_err(|e| anyhow!("config watch: {e}"))?;
    Ok(())
}

fn key_code(name: &str) -> Result<u16> {
    name.parse::<KeyCode>()
        .map(|k| k.code())
        .map_err(|_| anyhow!("unknown key name {name}"))
}

pub fn snapshot(
    cfg: &Config,
    mut keymap: Keymap,
    layout: Layout,
    out: &std::path::Path,
    tap: &[String],
    hold: &[String],
    scale: u32,
) -> Result<()> {
    let mut renderer = Renderer::new(cfg);
    if cfg.mode == KeyMode::Text {
        let (w, h) = renderer.strip_dimensions();
        let mut pixmap =
            Pixmap::new(w * scale, h * scale).ok_or_else(|| anyhow!("empty pixmap"))?;
        let mut strip = new_strip(cfg);
        let mut held: HashSet<u16> = HashSet::new();
        let now = Instant::now();
        for chord in tap {
            let codes: Vec<u16> = chord.split('+').map(key_code).collect::<Result<_>>()?;
            let Some((last, mods)) = codes.split_last() else {
                continue;
            };
            for m in mods {
                strip.press(&keymap, &held, *m, now);
                keymap.feed(*m, true);
                held.insert(*m);
            }
            strip.press(&keymap, &held, *last, now);
            keymap.feed(*last, true);
            keymap.feed(*last, false);
            strip.release(*last, now);
            for m in mods {
                keymap.feed(*m, false);
                strip.release(*m, now);
                held.remove(m);
            }
        }
        let items = strip.items(now + Duration::from_secs(1));
        renderer.draw_strip(&mut pixmap, scale as f32, &items);
        pixmap.save_png(out)?;
        return Ok(());
    }
    let (w, h) = renderer.size(&layout);
    let mut pixmap = Pixmap::new(w * scale, h * scale).ok_or_else(|| anyhow!("empty pixmap"))?;
    for name in tap {
        let code = key_code(name)?;
        keymap.feed(code, true);
        keymap.feed(code, false);
    }
    let mut glow = HashMap::new();
    for name in hold {
        let code = key_code(name)?;
        keymap.feed(code, true);
        glow.insert(code, 1.0);
    }
    renderer.draw(&mut pixmap, scale as f32, &layout, &keymap, &glow);
    pixmap.save_png(out)?;
    Ok(())
}

fn new_strip(cfg: &Config) -> Strip {
    Strip::new(
        cfg.text.compose,
        cfg.text.show == "shortcuts",
        if cfg.text.space.is_empty() {
            " ".into()
        } else {
            cfg.text.space.clone()
        },
        cfg.text.symbols.clone(),
        cfg.text.max_keys,
        Duration::from_millis(cfg.text.timeout_ms),
        Duration::from_millis(cfg.text.fade_ms.max(1)),
    )
}
