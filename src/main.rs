use anyhow::Result;
use clap::Parser;
use std::fs::{File, OpenOptions, TryLockError};
use std::io::{Read, Write};
use std::path::PathBuf;

use keyglow::config::{Config, KeyboardKind};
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

fn single_instance(toggle: bool, dim: bool) -> Result<Option<File>> {
    let mut file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(lock_path())?;
    match file.try_lock() {
        Ok(()) if dim => Ok(None),
        Ok(()) => {
            file.set_len(0)?;
            write!(file, "{}", std::process::id())?;
            Ok(Some(file))
        }
        Err(TryLockError::WouldBlock) => {
            let mut text = String::new();
            file.read_to_string(&mut text)?;
            if toggle || dim {
                if let Ok(pid) = text.trim().parse::<i32>() {
                    let mut kill = std::process::Command::new("kill");
                    if dim {
                        kill.arg("-USR1");
                    }
                    let _ = kill.arg(pid.to_string()).status();
                }
            } else {
                eprintln!("keyglow: already running (use --toggle to stop it)");
            }
            Ok(None)
        }
        Err(TryLockError::Error(e)) => Err(e.into()),
    }
}

fn main() -> Result<()> {
    let cli = Cli::parse();

    let _lock = if cli.snapshot.is_none() {
        match single_instance(cli.toggle, cli.dim)? {
            Some(file) => Some(file),
            None => return Ok(()),
        }
    } else {
        None
    };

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
    if let Some(v) = cli.output {
        cfg.window.output = Some(v);
    }
    if let Some(v) = cli.opacity {
        cfg.window.opacity = v;
    }
    if let Some(v) = cli.unit {
        cfg.style.unit = v;
    }

    let keymap = keymap::Keymap::new(&cfg.xkb)?;
    let mut layout = layout::build(cfg.keyboard);
    layout.apply_overrides(&cfg.keys);

    if let Some(out) = cli.snapshot {
        return app::snapshot(&cfg, keymap, layout, &out, &cli.tap, &cli.hold);
    }

    app::run(cfg, keymap, layout)
}
