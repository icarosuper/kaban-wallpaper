//! Exibições em segundo plano. Cada `play` mantém travado um arquivo por monitor em
//! $XDG_RUNTIME_DIR; a trava some com o processo, então nunca sobra registro falso.

use anyhow::{Context, Result, bail, ensure};
use rustix::fs::{FlockOperation, flock};
use rustix::process::{Pid, Signal, kill_process};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// Nome usado quando o wallpaper vale para todos os monitores.
pub const ALL: &str = "all";

pub struct Running {
    pub output: String,
    pub pid: i32,
    pub wallpaper: PathBuf,
}

fn dir() -> Result<PathBuf> {
    let base = std::env::var_os("XDG_RUNTIME_DIR").context("XDG_RUNTIME_DIR não definido")?;
    let dir = PathBuf::from(base).join("kaban");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn open(output: &str) -> Result<File> {
    ensure!(!output.is_empty() && !output.contains('/') && !output.starts_with('.'), "monitor inválido: {output:?}");
    Ok(OpenOptions::new().read(true).write(true).create(true).truncate(false).open(dir()?.join(output))?)
}

/// Registra este processo como dono do monitor enquanto o arquivo devolvido existir.
pub fn claim(outputs: &[String], wallpaper: &Path) -> Result<Vec<File>> {
    let all = [ALL.to_string()];
    let outputs = if outputs.is_empty() { &all[..] } else { outputs };
    let wallpaper = wallpaper.canonicalize()?;
    outputs
        .iter()
        .map(|output| {
            let mut f = open(output)?;
            if flock(&f, FlockOperation::NonBlockingLockExclusive).is_err() {
                bail!("já há um wallpaper em {output}; use `start` para substituir ou `stop` para tirar");
            }
            f.set_len(0)?;
            write!(f, "{}\n{}", std::process::id(), wallpaper.display())?;
            Ok(f)
        })
        .collect()
}

pub fn running() -> Result<Vec<Running>> {
    let mut list = Vec::new();
    for entry in std::fs::read_dir(dir()?)? {
        let output = entry?.file_name().to_string_lossy().into_owned();
        let mut f = open(&output)?;
        if flock(&f, FlockOperation::NonBlockingLockShared).is_ok() {
            continue; // ninguém segura a trava: processo já terminou
        }
        let mut text = String::new();
        f.rewind()?;
        f.read_to_string(&mut text)?;
        if let Some((pid, wallpaper)) = text.split_once('\n')
            && let Ok(pid) = pid.parse()
        {
            list.push(Running { output, pid, wallpaper: wallpaper.into() });
        }
    }
    list.sort_by(|a, b| a.output.cmp(&b.output));
    Ok(list)
}

/// Um `start` nesses monitores tira o que está em `current`?
pub fn replaces(outputs: &[String], current: &str) -> bool {
    outputs.is_empty() || current == ALL || outputs.iter().any(|o| o == current)
}

/// Encerra os wallpapers dos monitores que `which` escolher e espera saírem.
/// Um processo pode ocupar vários monitores: nesse caso, todos eles são liberados.
pub fn stop(which: impl Fn(&str) -> bool) -> Result<Vec<Running>> {
    let mut targets = running()?;
    let pids: Vec<_> = targets.iter().filter(|r| which(&r.output)).map(|r| r.pid).collect();
    targets.retain(|r| pids.contains(&r.pid));
    for r in &targets {
        if let Some(pid) = Pid::from_raw(r.pid) {
            // Um mesmo processo pode ocupar vários monitores: "não existe" é normal.
            let _ = kill_process(pid, Signal::TERM);
        }
    }
    for r in &targets {
        for _ in 0..100 {
            if flock(open(&r.output)?, FlockOperation::NonBlockingLockShared).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
    Ok(targets)
}

/// Inicia `play` desligado do terminal, no lugar do que estiver nesses monitores.
pub fn start(wallpaper: &Path, outputs: &[String]) -> Result<()> {
    stop(|o| replaces(outputs, o))?;
    let log = dir()?.with_extension("log");
    let mut cmd = Command::new(std::env::current_exe()?);
    cmd.arg("play").arg(wallpaper.canonicalize()?);
    outputs.iter().for_each(|o| {
        cmd.args(["-o", o]);
    });
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(File::create(&log)?);
    // SAFETY: setsid é segura entre fork e exec.
    unsafe {
        cmd.pre_exec(|| {
            rustix::process::setsid()?;
            Ok(())
        });
    }
    let mut child = cmd.spawn()?;
    // Dá tempo de um erro de início aparecer.
    std::thread::sleep(Duration::from_millis(500));
    if child.try_wait()?.is_some() {
        bail!("o wallpaper não iniciou: {}", std::fs::read_to_string(log)?.trim());
    }
    Ok(())
}
