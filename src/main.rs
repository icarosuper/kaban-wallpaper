mod autostart;
mod completions;
mod control;
mod convert;
mod format;
mod image;
mod memory;
mod render;
mod style;
mod wallpaper;

use anyhow::{Context, Result, ensure};
use clap::{Parser, Subcommand};
use format::{Cell, Reader};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

const EXAMPLES: &str = "\
Examples:
  kaban compare video.mp4 --at 5            # image with every style
  kaban convert video.mp4 -n hikari -s contour
  kaban start hikari -o DP-3
  kaban stop

AI agents: run `kaban guide` first.";

/// Converts videos and GIFs to ASCII and shows them as animated wallpapers on Wayland.
///
/// The video is converted once into an .asciiw file, which stores only characters and colors.
/// Playback has no video to decode, so it uses almost no CPU or video memory.
#[derive(Parser)]
#[command(version, after_help = EXAMPLES, disable_help_subcommand = true)]
struct Cli {
    /// JSON output, for scripts and AI agents
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Show the full usage guide, written for AI agents
    Guide,
    /// Save an image with the same frame in every style, next to the original
    #[command(after_help = "Example:\n  kaban compare video.mp4 --at 5 -s contour,braille --cols 320,480,640 -o /tmp/comparison.png")]
    Compare(Box<convert::CompareOptions>),
    /// Convert a video or GIF and store it in the library
    #[command(
        after_help = "Examples:\n  kaban convert video.mp4 -n hikari --style contour\n  kaban convert mouse.gif --gain 1.5 --crop 1100x618+158+80\n  kaban convert video.mp4 -n test --start 10 --duration 5 --mono '#33ff66'"
    )]
    Convert(Box<convert::Options>),
    /// Show a wallpaper in the background, replacing the current one
    #[command(after_help = "Example:\n  kaban start hikari -o DP-3")]
    Start(Target),
    /// Remove the wallpapers started by this program
    Stop {
        /// Only the one on this monitor (repeatable) [default: all]
        #[arg(short, long = "output", add = completions::busy_monitors())]
        outputs: Vec<String>,
    },
    /// Show what is being displayed and where
    Status,
    /// Show a wallpaper until interrupted, without going to the background
    Play(Target),
    /// Reopen the wallpapers from the last `start`, as they were before a reboot
    Restore,
    /// Bring the wallpapers back automatically at login
    #[command(after_help = "Example:\n  kaban autostart enable")]
    Autostart {
        #[command(subcommand)]
        action: Autostart,
    },
    /// List the wallpapers in the library
    List,
    /// Show the details of a wallpaper
    Info {
        /// Name in the library or path to an .asciiw file
        #[arg(add = completions::wallpapers())]
        wallpaper: String,
    },
    /// List the monitors, with the names used by --output
    Monitors,
    /// Save one frame of a wallpaper as an image
    Snapshot {
        /// Name in the library or path to an .asciiw file
        #[arg(add = completions::wallpapers())]
        wallpaper: String,
        /// Output image, e.g. frame.png
        image: PathBuf,
        /// Frame number, starting at 0
        #[arg(long, default_value_t = 0)]
        frame: u32,
        /// Size in pixels
        #[arg(long, default_value = "1920x1080")]
        size: String,
    },
    /// Print the script that turns on Tab completion in a shell
    #[command(
        after_help = "Examples:\n  kaban completions fish > ~/.config/fish/completions/kaban.fish\n  kaban completions bash >> ~/.bashrc\n  kaban completions zsh >> ~/.zshrc    # after compinit"
    )]
    Completions { shell: completions::Shell },
}

#[derive(Subcommand)]
enum Autostart {
    /// Enable starting with the session, for this executable
    #[command(after_help = "Example:\n  kaban autostart enable --provider xdg")]
    Enable {
        /// What starts it [default: systemd if it manages the graphical session, otherwise xdg]
        #[arg(long, value_enum)]
        provider: Option<autostart::Provider>,
    },
    /// Disable it, without removing what is on screen
    Disable,
    /// Show whether it is enabled and what will be reopened
    Status,
}

#[derive(clap::Args)]
struct Target {
    /// Name in the library or path to an .asciiw file
    #[arg(add = completions::wallpapers())]
    wallpaper: String,
    /// Monitor, e.g. DP-3 (repeatable; see `monitors`) [default: all]
    #[arg(short, long = "output", add = completions::monitors())]
    outputs: Vec<String>,
}

/// XDG base directory: the one in the variable or, without it, `default` inside the home.
fn xdg_dir(var: &str, default: &str) -> Result<PathBuf> {
    std::env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(default)))
        .context("HOME is not set")
}

fn library() -> Result<PathBuf> {
    Ok(xdg_dir("XDG_DATA_HOME", ".local/share")?.join("kaban"))
}

fn in_library(name: &str) -> Result<PathBuf> {
    ensure!(
        !name.is_empty() && !name.starts_with('.') && !name.contains('/'),
        "invalid name: {name:?}"
    );
    Ok(library()?.join(format!("{name}.asciiw")))
}

fn resolve(wallpaper: &str) -> Result<PathBuf> {
    let path = PathBuf::from(wallpaper);
    if path.is_file() {
        return Ok(path);
    }
    let names: Vec<_> = library_files()?.iter().map(|p| name(p)).collect();
    let path = in_library(wallpaper).ok().filter(|p| p.is_file());
    path.with_context(|| {
        format!(
            "wallpaper {wallpaper:?} not found; in the library: [{}]. Create one with `convert`",
            names.join(", ")
        )
    })
}

fn library_files() -> Result<Vec<PathBuf>> {
    let mut files: Vec<_> = std::fs::read_dir(library()?)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|e| e == "asciiw"))
        .collect();
    files.sort();
    Ok(files)
}

fn name(path: &Path) -> String {
    path.file_stem().unwrap_or_default().to_string_lossy().into_owned()
}

fn describe(path: &Path) -> Result<Value> {
    let h = Reader::open(path)?.header;
    let fps = h.fps_milli as f64 / 1000.0;
    Ok(json!({
        "name": name(path), "path": path, "cols": h.cols, "rows": h.rows, "frames": h.frames, "fps": fps,
        "seconds": (h.frames as f64 / fps * 100.0).round() / 100.0, "bytes": std::fs::metadata(path)?.len(),
    }))
}

fn snapshot(wallpaper: &Path, output: &Path, frame: u32, size: &str) -> Result<()> {
    let parse = || {
        size.split_once('x')
            .and_then(|(w, h)| Some((w.parse::<u16>().ok()? as usize, h.parse::<u16>().ok()? as usize)))
    };
    let (w, h) = parse().context("use --size WIDTHxHEIGHT")?;
    let mut reader = Reader::open(wallpaper)?;
    ensure!(frame < reader.header.frames, "the wallpaper has {} frames", reader.header.frames);
    let mut cells = vec![Cell::default(); reader.header.cells()];
    for _ in 0..=frame {
        reader.next_frame(&mut cells)?;
    }
    let mut img = image::Image::new(w, h);
    render::Renderer::new(&reader.header, w, h)?.draw(&mut img.px, &cells);
    image::save(&img, output)
}

fn check_outputs(outputs: &[String]) -> Result<()> {
    let monitors = wallpaper::monitors()?;
    let names: Vec<_> = monitors.iter().map(|m| m.name.as_str()).collect();
    for o in outputs {
        ensure!(
            names.contains(&o.as_str()),
            "monitor {o:?} not found; available: {}",
            names.join(", ")
        );
    }
    Ok(())
}

fn status() -> Result<Value> {
    let list = control::running()?;
    Ok(list
        .iter()
        .map(|r| json!({"output": r.output, "name": name(&r.wallpaper), "path": r.wallpaper, "pid": r.pid}))
        .collect())
}

/// Fails only if nothing opened: on an error, systemd would also kill the ones that did open.
fn restore() -> Result<Value> {
    let entries = memory::load()?;
    let mut failed = Vec::new();
    for e in &entries {
        let outputs = if e.outputs.iter().any(|o| o == control::ALL) {
            &[][..]
        } else {
            &e.outputs[..]
        };
        let opened = Reader::open(&e.wallpaper).and_then(|_| control::start(&e.wallpaper, outputs));
        if let Err(err) = opened {
            failed.push(format!("{} on {}: {err:#}", e.wallpaper.display(), e.outputs.join(", ")));
        }
    }
    ensure!(
        failed.is_empty() || failed.len() < entries.len(),
        "no wallpaper was reopened; pick another one with `start`. {}",
        failed.join("; ")
    );
    failed.iter().for_each(|f| eprintln!("warning: {f}"));
    status()
}

fn run(command: Cmd) -> Result<Value> {
    Ok(match command {
        Cmd::Guide => {
            print!("{}", include_str!("guide.md"));
            Value::Null
        }
        Cmd::Compare(o) => {
            convert::compare(&o)?;
            json!({"image": o.output})
        }
        Cmd::Convert(o) => {
            let output = match (&o.output, &o.name) {
                (Some(p), _) => p.clone(),
                (None, name) => {
                    let stem = o.input.file_stem().context("the input has no file name")?.to_string_lossy();
                    std::fs::create_dir_all(library()?)?;
                    in_library(name.as_deref().unwrap_or(&stem))?
                }
            };
            let tone = convert::run(&o, &output)?;
            let mut v = describe(&output)?;
            v["contrast"] = json!((tone.contrast as f64 * 100.0).round() / 100.0);
            v
        }
        Cmd::Start(t) => {
            let path = resolve(&t.wallpaper)?;
            Reader::open(&path)?;
            check_outputs(&t.outputs)?;
            control::start(&path, &t.outputs)?;
            memory::started(&path, &t.outputs)?;
            status()?
        }
        Cmd::Stop { outputs } => {
            let which = |o: &str| outputs.is_empty() || outputs.iter().any(|x| x == o);
            let stopped = control::stop(which)?;
            memory::stopped(which)?;
            json!({"stopped": stopped.iter().map(|r| &r.output).collect::<Vec<_>>()})
        }
        Cmd::Status => status()?,
        Cmd::Play(t) => {
            let path = resolve(&t.wallpaper)?;
            let _claim = control::claim(&t.outputs, &path)?;
            wallpaper::run(&path, t.outputs)?;
            Value::Null
        }
        Cmd::Restore => restore()?,
        Cmd::Autostart { action } => match action {
            Autostart::Enable { provider } => autostart::enable(provider)?,
            Autostart::Disable => {
                autostart::disable()?;
                autostart::status()?
            }
            Autostart::Status => autostart::status()?,
        },
        Cmd::List => library_files()?
            .iter()
            .map(|f| describe(f).unwrap_or_else(|e| json!({"name": name(f), "path": f, "error": e.to_string()})))
            .collect(),
        Cmd::Info { wallpaper } => describe(&resolve(&wallpaper)?)?,
        Cmd::Monitors => wallpaper::monitors()?
            .iter()
            .map(|m| json!({"output": m.name, "width": m.width, "height": m.height, "scale": m.scale}))
            .collect(),
        Cmd::Snapshot {
            wallpaper,
            image,
            frame,
            size,
        } => {
            snapshot(&resolve(&wallpaper)?, &image, frame, &size)?;
            json!({"image": image})
        }
        Cmd::Completions { shell } => json!(completions::script(shell)),
    })
}

/// Version for people: one line per item, `field: value`.
fn text(v: &Value) -> String {
    match v {
        Value::Array(items) if items.is_empty() => "(none)".into(),
        Value::Array(items) => items.iter().map(text).collect::<Vec<_>>().join("\n"),
        Value::Object(fields) => fields
            .iter()
            .map(|(k, v)| format!("{k}: {}", plain(v)))
            .collect::<Vec<_>>()
            .join("  "),
        v => plain(v),
    }
}

fn plain(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(items) if items.is_empty() => "(none)".into(),
        Value::Array(items) => items.iter().map(plain).collect::<Vec<_>>().join(", "),
        Value::Object(_) => format!("[{}]", text(v)),
        v => v.to_string(),
    }
}

fn main() -> std::process::ExitCode {
    completions::answer::<Cli>();
    let cli = Cli::parse();
    match run(cli.command) {
        Ok(Value::Null) => {}
        Ok(v) if cli.json => println!("{v}"),
        Ok(v) => println!("{}", text(&v)),
        Err(e) => {
            if cli.json {
                eprintln!("{}", json!({"error": format!("{e:#}")}));
            } else {
                eprintln!("error: {e:#}");
            }
            return std::process::ExitCode::FAILURE;
        }
    }
    std::process::ExitCode::SUCCESS
}
