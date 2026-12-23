mod autostart;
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
Exemplos:
  kaban compare video.mp4 --at 5            # imagem com todos os métodos
  kaban convert video.mp4 -n hikari -s contour
  kaban start hikari -o DP-3
  kaban stop

Agentes de IA: rodem `kaban guide` primeiro.";

/// Converte vídeos e GIFs em ASCII e os exibe como wallpaper animado no Wayland.
///
/// O vídeo é convertido uma vez para um arquivo .asciiw, que guarda só caracteres e cores.
/// Na exibição não há vídeo para decodificar, então quase não se gasta CPU nem memória de vídeo.
#[derive(Parser)]
#[command(version, after_help = EXAMPLES, disable_help_subcommand = true)]
struct Cli {
    /// Saída em JSON, para scripts e agentes de IA
    #[arg(long, global = true)]
    json: bool,
    #[command(subcommand)]
    command: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
    /// Mostra o guia completo de uso, escrito para agentes de IA
    Guide,
    /// Salva uma imagem com o mesmo quadro em cada método, ao lado do original
    #[command(after_help = "Exemplo:\n  kaban compare video.mp4 --at 5 -s contour,braille --cols 320,480,640 -o /tmp/comparacao.png")]
    Compare(Box<convert::CompareOptions>),
    /// Converte um vídeo ou GIF e o guarda na biblioteca
    #[command(after_help = "Exemplos:\n  kaban convert video.mp4 -n hikari --style contour\n  kaban convert rato.gif --gain 1.5 --crop 1100x618+158+80\n  kaban convert video.mp4 -n teste --start 10 --duration 5 --mono '#33ff66'")]
    Convert(Box<convert::Options>),
    /// Exibe um wallpaper em segundo plano, no lugar do atual
    #[command(after_help = "Exemplo:\n  kaban start hikari -o DP-3")]
    Start(Target),
    /// Tira os wallpapers iniciados por este programa
    Stop {
        /// Só o deste monitor (pode repetir) [padrão: todos]
        #[arg(short, long = "output")]
        outputs: Vec<String>,
    },
    /// Mostra o que está sendo exibido e onde
    Status,
    /// Exibe um wallpaper até ser interrompido, sem ir para segundo plano
    Play(Target),
    /// Reabre os wallpapers do último `start`, como estavam antes de reiniciar
    Restore,
    /// Faz os wallpapers voltarem sozinhos ao entrar na sessão
    #[command(after_help = "Exemplo:\n  kaban autostart enable")]
    Autostart {
        #[command(subcommand)]
        action: Autostart,
    },
    /// Lista os wallpapers da biblioteca
    List,
    /// Mostra os dados de um wallpaper
    Info {
        /// Nome na biblioteca ou caminho de um .asciiw
        wallpaper: String,
    },
    /// Lista os monitores, com o nome usado em --output
    Monitors,
    /// Salva um quadro de um wallpaper como imagem
    Snapshot {
        /// Nome na biblioteca ou caminho de um .asciiw
        wallpaper: String,
        /// Imagem de saída, ex.: quadro.png
        image: PathBuf,
        /// Número do quadro, a partir de 0
        #[arg(long, default_value_t = 0)]
        frame: u32,
        /// Tamanho em pixels
        #[arg(long, default_value = "1920x1080")]
        size: String,
    },
}

#[derive(Subcommand)]
enum Autostart {
    /// Ativa o início com a sessão, para este executável
    #[command(after_help = "Exemplo:\n  kaban autostart enable --provider xdg")]
    Enable {
        /// Quem inicia [padrão: systemd, se ele controla a sessão gráfica; senão, xdg]
        #[arg(long, value_enum)]
        provider: Option<autostart::Provider>,
    },
    /// Desativa, sem tirar o que está na tela
    Disable,
    /// Mostra se está ativo e o que será reaberto
    Status,
}

#[derive(clap::Args)]
struct Target {
    /// Nome na biblioteca ou caminho de um .asciiw
    wallpaper: String,
    /// Monitor, ex.: DP-3 (pode repetir; veja `monitors`) [padrão: todos]
    #[arg(short, long = "output")]
    outputs: Vec<String>,
}

/// Pasta do padrão XDG: a da variável ou, sem ela, `default` dentro da home.
fn xdg_dir(var: &str, default: &str) -> Result<PathBuf> {
    std::env::var_os(var)
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(default)))
        .context("HOME não definido")
}

fn library() -> Result<PathBuf> {
    Ok(xdg_dir("XDG_DATA_HOME", ".local/share")?.join("kaban"))
}

fn in_library(name: &str) -> Result<PathBuf> {
    ensure!(!name.is_empty() && !name.starts_with('.') && !name.contains('/'), "nome inválido: {name:?}");
    Ok(library()?.join(format!("{name}.asciiw")))
}

fn resolve(wallpaper: &str) -> Result<PathBuf> {
    let path = PathBuf::from(wallpaper);
    if path.is_file() {
        return Ok(path);
    }
    let names: Vec<_> = library_files()?.iter().map(|p| name(p)).collect();
    let path = in_library(wallpaper).ok().filter(|p| p.is_file());
    path.with_context(|| format!("wallpaper {wallpaper:?} não encontrado; na biblioteca: [{}]. Crie com `convert`", names.join(", ")))
}

fn library_files() -> Result<Vec<PathBuf>> {
    let mut files: Vec<_> = std::fs::read_dir(library()?).into_iter().flatten().flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|e| e == "asciiw")).collect();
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
    let parse = || size.split_once('x').and_then(|(w, h)| Some((w.parse::<u16>().ok()? as usize, h.parse::<u16>().ok()? as usize)));
    let (w, h) = parse().context("use --size LARGURAxALTURA")?;
    let mut reader = Reader::open(wallpaper)?;
    ensure!(frame < reader.header.frames, "o wallpaper tem {} quadros", reader.header.frames);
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
        ensure!(names.contains(&o.as_str()), "monitor {o:?} não encontrado; disponíveis: {}", names.join(", "));
    }
    Ok(())
}

fn status() -> Result<Value> {
    let list = control::running()?;
    Ok(list.iter().map(|r| json!({"output": r.output, "name": name(&r.wallpaper), "path": r.wallpaper, "pid": r.pid})).collect())
}

/// Só dá erro se nada abriu: com erro, o systemd encerraria também os que abriram.
fn restore() -> Result<Value> {
    let entries = memory::load()?;
    let mut failed = Vec::new();
    for e in &entries {
        let outputs = if e.outputs.iter().any(|o| o == control::ALL) { &[][..] } else { &e.outputs[..] };
        let opened = Reader::open(&e.wallpaper).and_then(|_| control::start(&e.wallpaper, outputs));
        if let Err(err) = opened {
            failed.push(format!("{} em {}: {err:#}", e.wallpaper.display(), e.outputs.join(", ")));
        }
    }
    ensure!(failed.is_empty() || failed.len() < entries.len(), "nenhum wallpaper reaberto; escolha outro com `start`. {}", failed.join("; "));
    failed.iter().for_each(|f| eprintln!("aviso: {f}"));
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
                    let stem = o.input.file_stem().context("entrada sem nome")?.to_string_lossy();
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
        Cmd::List => library_files()?.iter().map(|f| describe(f).unwrap_or_else(|e| json!({"name": name(f), "path": f, "error": e.to_string()}))).collect(),
        Cmd::Info { wallpaper } => describe(&resolve(&wallpaper)?)?,
        Cmd::Monitors => wallpaper::monitors()?.iter().map(|m| json!({"output": m.name, "width": m.width, "height": m.height, "scale": m.scale})).collect(),
        Cmd::Snapshot { wallpaper, image, frame, size } => {
            snapshot(&resolve(&wallpaper)?, &image, frame, &size)?;
            json!({"image": image})
        }
    })
}

/// Versão para pessoas: uma linha por item, `campo: valor`.
fn text(v: &Value) -> String {
    match v {
        Value::Array(items) if items.is_empty() => "(nenhum)".into(),
        Value::Array(items) => items.iter().map(text).collect::<Vec<_>>().join("\n"),
        Value::Object(fields) => fields.iter().map(|(k, v)| format!("{k}: {}", plain(v))).collect::<Vec<_>>().join("  "),
        v => plain(v),
    }
}

fn plain(v: &Value) -> String {
    match v {
        Value::String(s) => s.clone(),
        Value::Array(items) if items.is_empty() => "(nenhum)".into(),
        Value::Array(items) => items.iter().map(plain).collect::<Vec<_>>().join(", "),
        Value::Object(_) => format!("[{}]", text(v)),
        v => v.to_string(),
    }
}

fn main() -> std::process::ExitCode {
    let cli = Cli::parse();
    match run(cli.command) {
        Ok(Value::Null) => {}
        Ok(v) if cli.json => println!("{v}"),
        Ok(v) => println!("{}", text(&v)),
        Err(e) => {
            if cli.json {
                eprintln!("{}", json!({"error": format!("{e:#}")}));
            } else {
                eprintln!("erro: {e:#}");
            }
            return std::process::ExitCode::FAILURE;
        }
    }
    std::process::ExitCode::SUCCESS
}
