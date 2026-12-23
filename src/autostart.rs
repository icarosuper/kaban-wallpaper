//! Início com a sessão: instala algo que roda `kaban restore` depois que o Wayland abre.

use anyhow::{Context, Result, bail, ensure};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

const UNIT: &str = "kaban.service";

#[derive(Clone, Copy, PartialEq, clap::ValueEnum)]
pub enum Provider {
    /// Serviço de usuário, ligado ao graphical-session.target
    Systemd,
    /// Arquivo em ~/.config/autostart, para ambientes como o KDE
    Xdg,
}

impl Provider {
    fn file(self) -> Result<PathBuf> {
        let config = crate::xdg_dir("XDG_CONFIG_HOME", ".config")?;
        Ok(match self {
            Provider::Systemd => config.join("systemd/user").join(UNIT),
            Provider::Xdg => config.join("autostart/kaban.desktop"),
        })
    }

    fn enabled(self) -> Result<bool> {
        Ok(self.file()?.is_file() && (self == Provider::Xdg || systemctl_ok(&["is-enabled", "--quiet", UNIT])))
    }
}

fn systemctl_ok(args: &[&str]) -> bool {
    Command::new("systemctl").arg("--user").args(args).output().is_ok_and(|o| o.status.success())
}

fn systemctl(args: &[&str]) -> Result<()> {
    let out = Command::new("systemctl").arg("--user").args(args).output().context("executando systemctl; sem systemd, use --provider xdg")?;
    ensure!(out.status.success(), "systemctl --user {}: {}", args.join(" "), String::from_utf8_lossy(&out.stderr).trim());
    Ok(())
}

/// `RemainAfterExit` mantém vivos os `play` que o `restore` deixa em segundo plano.
fn contents(provider: Provider, exe: &str) -> String {
    match provider {
        Provider::Systemd => format!(
            "\
[Unit]
Description=Kaban: wallpapers animados em ASCII
PartOf=graphical-session.target
After=graphical-session.target
Requisite=graphical-session.target

[Service]
Type=oneshot
RemainAfterExit=yes
ExecStart=\"{exe}\" restore

[Install]
WantedBy=graphical-session.target
"
        ),
        Provider::Xdg => format!(
            "\
[Desktop Entry]
Type=Application
Name=Kaban
Comment=Wallpapers animados em ASCII
Exec=\"{exe}\" restore
NoDisplay=true
"
        ),
    }
}

/// Recusa os caracteres que teriam significado especial nos arquivos gerados.
fn checked(exe: &Path) -> Result<&str> {
    let ok = |s: &&str| !s.contains(['"', '\\', '%', '$', '`', '\n']);
    exe.to_str().filter(ok).with_context(|| format!("caminho do programa não aceito no autostart: {exe:?}; instale em outra pasta"))
}

pub fn enable(provider: Option<Provider>) -> Result<Value> {
    let provider = provider.unwrap_or_else(|| {
        let systemd = systemctl_ok(&["is-active", "--quiet", "graphical-session.target"]);
        if systemd { Provider::Systemd } else { Provider::Xdg }
    });
    let exe = std::env::current_exe()?;
    let text = contents(provider, checked(&exe)?);
    // Só um por vez, para o `restore` não rodar em dobro.
    disable()?;
    let file = provider.file()?;
    std::fs::create_dir_all(file.parent().context("caminho sem pasta")?)?;
    std::fs::write(&file, text).with_context(|| format!("salvando {}", file.display()))?;
    if provider == Provider::Systemd
        && let Err(e) = systemctl(&["daemon-reload"]).and_then(|()| systemctl(&["enable", UNIT]))
    {
        let _ = std::fs::remove_file(&file);
        bail!("{e:#}");
    }
    status()
}

/// Não mexe no que está na tela.
pub fn disable() -> Result<()> {
    let unit = Provider::Systemd.file()?;
    if unit.is_file() {
        systemctl(&["disable", UNIT])?;
        std::fs::remove_file(unit)?;
        systemctl(&["daemon-reload"])?;
    }
    let desktop = Provider::Xdg.file()?;
    if desktop.is_file() {
        std::fs::remove_file(desktop)?;
    }
    Ok(())
}

pub fn status() -> Result<Value> {
    let restores = crate::memory::to_json(&crate::memory::load()?);
    for (provider, name) in [(Provider::Systemd, "systemd"), (Provider::Xdg, "xdg")] {
        if provider.enabled()? {
            return Ok(json!({"enabled": true, "provider": name, "file": provider.file()?, "restores": restores}));
        }
    }
    Ok(json!({"enabled": false, "restores": restores}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn caminho_do_programa() {
        let exe = checked(Path::new("/home/a b/kaban")).unwrap();
        assert!(contents(Provider::Systemd, exe).contains("ExecStart=\"/home/a b/kaban\" restore\n"));
        assert!(contents(Provider::Xdg, exe).contains("Exec=\"/home/a b/kaban\" restore\n"));
        assert!(checked(Path::new("/home/%h/kaban")).is_err());
        assert!(checked(Path::new("/home/a\nb/kaban")).is_err());
    }
}
