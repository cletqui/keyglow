use anyhow::Result;
use clap::Parser;
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::PathBuf;

use keyglow::config::{Config, KeyboardKind, Mode};
use keyglow::{app, keymap, layout};

#[derive(Parser)]
#[command(
    version,
    about = "On-screen keyboard overlay that lights up the keys you press"
)]
struct Cli {
    #[arg(long, value_name = "FILE")]
    config: Option<PathBuf>,
    #[arg(long)]
    layout: Option<String>,
    #[arg(long)]
    variant: Option<String>,
    #[arg(long)]
    options: Option<String>,
    #[arg(long)]
    model: Option<String>,
    #[arg(long, value_enum)]
    keyboard: Option<Kind>,
    #[arg(
        long,
        value_enum,
        help = "keyboard (lit layout) or text (stream of typed keys)"
    )]
    mode: Option<ModeArg>,
    #[arg(long)]
    anchor: Option<String>,
    #[arg(
        long,
        help = "Output name, or `focused` to follow the focused output (niri)"
    )]
    output: Option<String>,
    #[arg(long)]
    opacity: Option<f32>,
    #[arg(long)]
    unit: Option<f32>,
    #[arg(
        long,
        help = "Stop the running instance if there is one, otherwise start"
    )]
    toggle: bool,
    #[arg(
        long,
        help = "Dim or restore the running instance, to see what is behind it"
    )]
    dim: bool,
    #[arg(long, help = "Cycle off, keyboard, text, off")]
    cycle: bool,
    #[arg(
        long,
        value_name = "PNG",
        help = "Render one frame to a PNG file and exit"
    )]
    snapshot: Option<PathBuf>,
    #[arg(
        long,
        value_delimiter = ',',
        help = "With --snapshot: keys to tap first, e.g. KEY_O"
    )]
    tap: Vec<String>,
    #[arg(
        long,
        value_delimiter = ',',
        help = "With --snapshot: keys held down, e.g. KEY_RIGHTALT"
    )]
    hold: Vec<String>,
    #[arg(
        long,
        default_value_t = 1,
        help = "With --snapshot: integer output scale to render at"
    )]
    scale: u32,
}

#[derive(clap::ValueEnum, Clone, Copy)]
enum ModeArg {
    Keyboard,
    Text,
}

#[derive(clap::ValueEnum, Clone, Copy)]
enum Kind {
    Ansi,
    Iso,
}

fn lock_path() -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    dir.join("keyglow.lock")
}

fn mode_name(mode: Mode) -> &'static str {
    match mode {
        Mode::Keyboard => "keyboard",
        Mode::Text => "text",
    }
}

fn claim(file: &mut File, mode: Mode) -> Result<()> {
    file.set_len(0)?;
    file.seek(SeekFrom::Start(0))?;
    write!(file, "{} {}", std::process::id(), mode_name(mode))?;
    Ok(())
}

fn running_mode() -> Option<Mode> {
    let mut file = OpenOptions::new()
        .read(true)
        .write(true)
        .open(lock_path())
        .ok()?;
    match file.try_lock() {
        Ok(()) => None,
        Err(TryLockError::WouldBlock) => {
            let mut text = String::new();
            file.read_to_string(&mut text).ok()?;
            Some(if text.split_whitespace().nth(1) == Some("text") {
                Mode::Text
            } else {
                Mode::Keyboard
            })
        }
        Err(TryLockError::Error(_)) => None,
    }
}

fn single_instance(toggle: bool, dim: bool, mode: Mode) -> Result<Option<File>> {
    let mut file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(lock_path())?;
    match file.try_lock() {
        Ok(()) if dim => Ok(None),
        Ok(()) => {
            claim(&mut file, mode)?;
            Ok(Some(file))
        }
        Err(TryLockError::WouldBlock) => {
            let mut text = String::new();
            file.read_to_string(&mut text)?;
            let mut parts = text.split_whitespace();
            let pid = parts.next().and_then(|p| p.parse::<i32>().ok());
            let running = parts.next().unwrap_or("keyboard");
            if !toggle && !dim {
                eprintln!("keyglow: already running (use --toggle to stop it)");
                return Ok(None);
            }
            if let Some(pid) = pid {
                let mut kill = std::process::Command::new("kill");
                if dim {
                    kill.arg("-USR1");
                }
                let _ = kill.arg(pid.to_string()).status();
            }
            if dim || running == mode_name(mode) {
                return Ok(None);
            }
            for _ in 0..40 {
                std::thread::sleep(std::time::Duration::from_millis(50));
                if file.try_lock().is_ok() {
                    claim(&mut file, mode)?;
                    return Ok(Some(file));
                }
            }
            Ok(None)
        }
        Err(TryLockError::Error(e)) => Err(e.into()),
    }
}

fn main() -> Result<()> {
    let mut cli = Cli::parse();
    let reloaded = std::env::var("KEYGLOW_RELOAD").ok();
    if reloaded.is_some() {
        cli.toggle = false;
        cli.dim = false;
        cli.cycle = false;
    }

    let mut cfg = Config::load(cli.config.as_deref())?;
    if let Some(v) = cli.layout {
        cfg.xkb.layout = Some(v);
    }
    if let Some(v) = cli.variant {
        cfg.xkb.variant = Some(v);
    }
    if let Some(v) = cli.options {
        cfg.xkb.options = Some(v);
    }
    if let Some(v) = cli.model {
        cfg.xkb.model = Some(v);
    }
    if let Some(k) = cli.keyboard {
        cfg.keyboard = match k {
            Kind::Ansi => KeyboardKind::Ansi,
            Kind::Iso => KeyboardKind::Iso,
        };
    }
    if let Some(v) = cli.anchor {
        cfg.window.anchor = v;
    }
    if let Some(m) = cli.mode {
        cfg.mode = match m {
            ModeArg::Keyboard => Mode::Keyboard,
            ModeArg::Text => Mode::Text,
        };
    }
    if let Some(v) = cli.output {
        cfg.window.output = Some(v);
    }
    if let Some(v) = cli.opacity {
        cfg.window.opacity = v;
    }
    if let Some(v) = cli.unit {
        cfg.style.unit = v;
    }

    if let Some(m) = reloaded.as_deref() {
        cfg.mode = if m == "text" {
            Mode::Text
        } else {
            Mode::Keyboard
        };
    }

    let mut toggle = cli.toggle;
    if cli.cycle {
        toggle = true;
        cfg.mode = match running_mode() {
            None => Mode::Keyboard,
            Some(_) => Mode::Text,
        };
    }

    let _lock = if cli.snapshot.is_none() {
        match single_instance(toggle, cli.dim, cfg.mode)? {
            Some(file) => Some(file),
            None => return Ok(()),
        }
    } else {
        None
    };

    let keymap = keymap::Keymap::new(&cfg.xkb)?;
    let mut layout = layout::build(cfg.keyboard);
    if cfg.fn_key {
        layout.add_fn();
    }
    layout.add_arrows(cfg.arrows.style, cfg.arrows.placement, cfg.arrows.gap);
    if cfg.fn_key
        || (cfg.arrows.style != keyglow::config::ArrowStyle::None
            && cfg.arrows.placement == keyglow::config::ArrowPlacement::Under)
    {
        layout.align_bottom();
    }
    layout.apply_overrides(&cfg.keys);

    if let Some(out) = cli.snapshot {
        return app::snapshot(
            &cfg,
            keymap,
            layout,
            &out,
            &cli.tap,
            &cli.hold,
            cli.scale.max(1),
        );
    }

    app::run(cfg, keymap, layout, Config::path(cli.config.as_deref()))
}
