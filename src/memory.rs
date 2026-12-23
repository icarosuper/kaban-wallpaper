//! What should be on each monitor, so `restore` can reopen it after a reboot.
//! Only `start` and `stop` change this list; a process that crashed stays in it.

use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// A `play` process: one wallpaper and its monitors (`control::ALL` = all of them).
#[derive(Clone, Debug, PartialEq)]
pub struct Entry {
    pub wallpaper: PathBuf,
    pub outputs: Vec<String>,
}

fn file() -> Result<PathBuf> {
    Ok(crate::xdg_dir("XDG_STATE_HOME", ".local/state")?.join("kaban/wallpapers.json"))
}

pub fn load() -> Result<Vec<Entry>> {
    let file = file()?;
    let text = match std::fs::read_to_string(&file) {
        Ok(text) => text,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(vec![]),
        Err(e) => return Err(e).with_context(|| format!("reading {}", file.display())),
    };
    Ok(parse(&text).unwrap_or_else(|| {
        eprintln!("warning: {} is corrupt and was ignored; use `start` to recreate it", file.display());
        vec![]
    }))
}

fn save(entries: &[Entry]) -> Result<()> {
    let file = file()?;
    std::fs::create_dir_all(file.parent().context("path has no parent folder")?)?;
    // Atomic swap: a crash midway does not leave a half-written file.
    let tmp = file.with_extension(format!("{}.tmp", std::process::id()));
    std::fs::write(&tmp, format!("{:#}\n", to_json(entries)))?;
    std::fs::rename(&tmp, &file).with_context(|| format!("saving {}", file.display()))
}

pub fn to_json(entries: &[Entry]) -> Value {
    entries.iter().map(|e| json!({"path": e.wallpaper, "outputs": e.outputs})).collect()
}

fn parse(text: &str) -> Option<Vec<Entry>> {
    let entry = |v: &Value| {
        let outputs = v["outputs"]
            .as_array()?
            .iter()
            .map(|o| Some(o.as_str()?.to_string()))
            .collect::<Option<Vec<_>>>()?;
        Some(Entry {
            wallpaper: v["path"].as_str()?.into(),
            outputs,
        })
    };
    serde_json::from_str::<Value>(text).ok()?.as_array()?.iter().map(entry).collect()
}

/// Forgets the processes holding any monitor picked by `which`, as `control::stop` does.
fn remove(entries: &mut Vec<Entry>, which: impl Fn(&str) -> bool) {
    entries.retain(|e| !e.outputs.iter().any(|o| which(o)));
}

pub fn started(wallpaper: &Path, outputs: &[String]) -> Result<()> {
    let mut entries = load()?;
    remove(&mut entries, |o| crate::control::replaces(outputs, o));
    let outputs = if outputs.is_empty() {
        vec![crate::control::ALL.into()]
    } else {
        outputs.to_vec()
    };
    entries.push(Entry {
        wallpaper: wallpaper.canonicalize()?,
        outputs,
    });
    save(&entries)
}

pub fn stopped(which: impl Fn(&str) -> bool) -> Result<()> {
    let mut entries = load()?;
    remove(&mut entries, which);
    save(&entries)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::control::{ALL, replaces};

    fn entry(wallpaper: &str, outputs: &[&str]) -> Entry {
        Entry {
            wallpaper: wallpaper.into(),
            outputs: outputs.iter().map(|o| o.to_string()).collect(),
        }
    }

    #[test]
    fn json_round_trip() {
        let entries = vec![entry("/a b.asciiw", &["DP-2", "DP-3"]), entry("/c.asciiw", &[ALL])];
        assert_eq!(parse(&to_json(&entries).to_string()), Some(entries));
        assert_eq!(parse("[{\"path\": 1}]"), None);
        assert_eq!(parse("{"), None);
    }

    #[test]
    fn start_forgets_only_what_it_replaces() {
        let all = vec![entry("/a", &["DP-2", "DP-3"]), entry("/b", &["DP-4"])];
        let after = |outputs: &[&str]| {
            let outputs: Vec<String> = outputs.iter().map(|o| o.to_string()).collect();
            let mut e = all.clone();
            remove(&mut e, |o| replaces(&outputs, o));
            e
        };
        // The /a process goes away entirely, even if only one of its monitors is replaced.
        assert_eq!(after(&["DP-3"]), all[1..]);
        assert_eq!(after(&["DP-9"]), all);
        assert_eq!(after(&[]), []);

        let mut e = vec![entry("/a", &[ALL])];
        remove(&mut e, |o| replaces(&["DP-3".into()], o));
        assert_eq!(e, []);
    }
}
