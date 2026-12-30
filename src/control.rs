//! Background playback. Each `play` keeps one file per monitor locked in
//! $XDG_RUNTIME_DIR; the lock goes away with the process, so no false record is ever left behind.

use crate::effect::Effects;
use anyhow::{Context, Result, bail, ensure};
use rustix::fs::{FlockOperation, flock};
use rustix::process::{Pid, Signal, kill_process};
use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

/// Name used when the wallpaper applies to every monitor.
pub const ALL: &str = "all";

pub struct Running {
    pub output: String,
    pub pid: i32,
    pub wallpaper: PathBuf,
    pub effects: Effects,
}

fn dir() -> Result<PathBuf> {
    let base = std::env::var_os("XDG_RUNTIME_DIR").context("XDG_RUNTIME_DIR is not set")?;
    let dir = PathBuf::from(base).join("kaban");
    std::fs::create_dir_all(&dir)?;
    Ok(dir)
}

fn open(output: &str) -> Result<File> {
    ensure!(
        !output.is_empty() && !output.contains('/') && !output.starts_with('.'),
        "invalid monitor: {output:?}"
    );
    Ok(OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir()?.join(output))?)
}

/// Registers this process as the owner of the monitor for as long as the returned file exists.
pub fn claim(outputs: &[String], wallpaper: &Path, effects: Effects) -> Result<Vec<File>> {
    let all = [ALL.to_string()];
    let outputs = if outputs.is_empty() { &all[..] } else { outputs };
    let wallpaper = wallpaper.canonicalize()?;
    outputs
        .iter()
        .map(|output| {
            let mut f = open(output)?;
            if flock(&f, FlockOperation::NonBlockingLockExclusive).is_err() {
                bail!("there is already a wallpaper on {output}; use `start` to replace it or `stop` to remove it");
            }
            f.set_len(0)?;
            // First line: the process and, if there are any, the effects.
            let effect = effects.name().map(|e| format!(" {e}")).unwrap_or_default();
            write!(f, "{}{effect}\n{}", std::process::id(), wallpaper.display())?;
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
            continue; // nobody holds the lock: the process has already ended
        }
        let mut text = String::new();
        f.rewind()?;
        f.read_to_string(&mut text)?;
        if let Some((owner, wallpaper)) = text.split_once('\n')
            && let (pid, effects) = owner.split_once(' ').unwrap_or((owner, ""))
            && let Ok(pid) = pid.parse()
        {
            list.push(Running {
                output,
                pid,
                wallpaper: wallpaper.into(),
                effects: Effects::from_name(effects),
            });
        }
    }
    list.sort_by(|a, b| a.output.cmp(&b.output));
    Ok(list)
}

/// Does a `start` on these monitors remove what is on `current`?
pub fn replaces(outputs: &[String], current: &str) -> bool {
    outputs.is_empty() || current == ALL || outputs.iter().any(|o| o == current)
}

/// Ends the wallpapers on the monitors picked by `which` and waits for them to exit.
/// A process may hold several monitors: in that case, all of them are released.
pub fn stop(which: impl Fn(&str) -> bool) -> Result<Vec<Running>> {
    let mut targets = running()?;
    let pids: Vec<_> = targets.iter().filter(|r| which(&r.output)).map(|r| r.pid).collect();
    targets.retain(|r| pids.contains(&r.pid));
    for r in &targets {
        if let Some(pid) = Pid::from_raw(r.pid) {
            // One process may hold several monitors: "no such process" is normal.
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

/// Starts `play` detached from the terminal, replacing whatever is on these monitors.
pub fn start(wallpaper: &Path, outputs: &[String], effects: Effects) -> Result<()> {
    stop(|o| replaces(outputs, o))?;
    let log = dir()?.with_extension("log");
    let mut cmd = Command::new(std::env::current_exe()?);
    cmd.arg("play").arg(wallpaper.canonicalize()?);
    outputs.iter().for_each(|o| {
        cmd.args(["-o", o]);
    });
    if let Some(e) = effects.name() {
        cmd.args(["--effect", &e]);
    }
    cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(File::create(&log)?);
    // SAFETY: setsid is safe between fork and exec.
    unsafe {
        cmd.pre_exec(|| {
            rustix::process::setsid()?;
            Ok(())
        });
    }
    let mut child = cmd.spawn()?;
    // Give a startup error time to show up.
    std::thread::sleep(Duration::from_millis(500));
    if child.try_wait()?.is_some() {
        bail!("the wallpaper did not start: {}", std::fs::read_to_string(log)?.trim());
    }
    Ok(())
}
