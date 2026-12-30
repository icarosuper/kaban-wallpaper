//! Tab completion. The shell calls `kaban` itself on every Tab (`COMPLETE=SHELL` in the environment),
//! so wallpapers and monitors are always current.

use clap::{CommandFactory, ValueEnum};
use clap_complete::engine::{ArgValueCandidates, ArgValueCompleter, CompletionCandidate, PathCompleter, ValueCompleter};
use clap_complete::env::CompleteEnv;
use std::ffi::OsStr;

const BIN: &str = "kaban";

#[derive(Clone, Copy, ValueEnum)]
pub enum Shell {
    Fish,
    Bash,
    Zsh,
}

/// Answers the shell and exits, if this is a completion request. Must run before anything is printed.
pub fn answer<C: CommandFactory>() {
    CompleteEnv::with_factory(C::command).bin(BIN).complete();
}

/// Script that turns completion on. It asks the installed `kaban` for the rest, so it does not age.
pub fn script(shell: Shell) -> &'static str {
    match shell {
        Shell::Fish => "command -q kaban; and COMPLETE=fish kaban | source",
        Shell::Bash => "command -v kaban >/dev/null && source <(COMPLETE=bash kaban)",
        Shell::Zsh => "command -v kaban >/dev/null && source <(COMPLETE=zsh kaban)",
    }
}

// Below, errors become "no suggestions": a message in the middle of the prompt would only get in the way.

/// Names in the library or, if none matches, paths to .asciiw files.
pub fn wallpapers() -> ArgValueCompleter {
    ArgValueCompleter::new(|current: &OsStr| {
        let typed = current.to_string_lossy();
        let files = crate::library_files().unwrap_or_default();
        let names: Vec<_> = files
            .iter()
            .map(|f| crate::name(f))
            .filter(|n| n.starts_with(&*typed))
            .map(CompletionCandidate::new)
            .collect();
        if names.is_empty() {
            PathCompleter::file()
                .filter(|p| p.extension().is_some_and(|e| e == "asciiw"))
                .complete(current)
        } else {
            names
        }
    })
}

/// Screen effects. The shell completes each item of the list.
pub fn effects() -> ArgValueCandidates {
    ArgValueCandidates::new(|| {
        let values = crate::effect::Effect::value_variants().iter().filter_map(|e| e.to_possible_value());
        values
            .map(|v| CompletionCandidate::new(v.get_name()).help(v.get_help().cloned()))
            .collect()
    })
}

/// Connected monitors.
pub fn monitors() -> ArgValueCandidates {
    ArgValueCandidates::new(|| {
        let list = crate::wallpaper::monitors().unwrap_or_default();
        list.iter()
            .map(|m| CompletionCandidate::new(&m.name).help(Some(format!("{}x{}", m.width, m.height).into())))
            .collect()
    })
}

/// Monitors with a wallpaper, with its name.
pub fn busy_monitors() -> ArgValueCandidates {
    ArgValueCandidates::new(|| {
        let list = crate::control::running().unwrap_or_default();
        list.iter()
            .map(|r| CompletionCandidate::new(&r.output).help(Some(crate::name(&r.wallpaper).into())))
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scripts_ask_for_their_own_shell() {
        for shell in Shell::value_variants() {
            let name = shell.to_possible_value().unwrap();
            assert!(script(*shell).contains(&format!("COMPLETE={} {BIN}", name.get_name())));
        }
    }
}
