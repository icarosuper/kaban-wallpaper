# Kaban

Converte vídeos e GIFs em ASCII colorido e os exibe como wallpaper animado no Wayland.

O vídeo é convertido uma vez para um arquivo `.asciiw`, que guarda só caracteres e cores.
Na exibição não há vídeo para decodificar: o programa desenha as letras na CPU, apenas as que
mudaram, e não abre contexto na GPU.

## Requisitos

- Wayland, em um compositor com `wlr-layer-shell` (testado só no niri). X11 e GNOME não funcionam
- `ffmpeg` e `ffprobe`, apenas para converter e para o `snapshot`

## Instalação

```sh
curl -fsSL https://raw.githubusercontent.com/icarosuper/kaban-wallpaper/master/install.sh | bash
```

Baixa a última release (x86_64 ou aarch64), confere o checksum e instala em `~/.local/bin`. Rode de novo para atualizar.
Para compilar, com Rust: `cargo install --path .`

## Uso

```fish
kaban compare video.mp4 --at 5                  # imagem com todos os métodos
kaban convert video.mp4 -n nome --style contour # salva em ~/.local/share/kaban
kaban start nome -o DP-3                        # sem -o, usa todos os monitores
kaban status
kaban stop
kaban autostart enable                          # volta sozinho ao entrar na sessão
```

Todos os comandos têm `--help`. Para agentes de IA há o `kaban guide` e a opção `--json`.

Métodos (`--style`): `brightness`, `contour`, `lines`, `blocks` e `braille`.

O tom é medido no vídeo inteiro, e os escuros são clareados. Ajustes úteis no `convert` (todos em `convert --help`):

| Opção | Efeito |
|---|---|
| `--cols 480` | Mais colunas = mais detalhe, letras menores. As linhas saem do tamanho do monitor |
| `--fit contain` | Mostra o vídeo inteiro, com margens, em vez de cortar para preencher |
| `--start 10 --duration 5` | Usa só um trecho |
| `--crop 1100x618+158+80` | Recorta o original |
| `--gain 1.5` | Clareia, além do tom automático |
| `--contrast 1.6` | Tom manual: menor clareia, maior escurece |
| `--bg 0` | Letras sobre fundo liso, sem a cor atrás delas (padrão: 0.3) |
| `--ramp " .oO@"` | Escolhe os caracteres, em qualquer ordem |
| `--sharpen 1` | Realça os traços |
| `--edge 0.1` | Menor = mais contornos |
| `--mono "#33ff66"` | Uma cor só |

## Código

- `src/format.rs`: formato `.asciiw` (descrito no topo do arquivo)
- `src/convert.rs`: vídeo → `.asciiw`
- `src/style.rs`: os métodos de conversão
- `src/control.rs`: exibição em segundo plano (`start`, `stop`, `status`)
- `src/memory.rs`: o que reabrir no `restore`
- `src/autostart.rs`: início com a sessão (systemd ou XDG)
- `src/guide.md`: texto do comando `guide`
- `src/render.rs`: desenho das letras
- `src/wallpaper.rs`: Wayland

## Limitações

- Escala fracionária: funciona, mas pode ficar levemente borrado.
- Monitores girados: informe o tamanho com `--size`.
- Em compositor sem systemd nem XDG autostart, ponha `kaban restore` no autostart dele.
- A fonte é fixa (Liberation Mono Bold, embutida; licença em `assets/`).

## Licença

[GPL-3.0](LICENSE). A fonte Liberation Mono, embutida no programa, tem licença própria (SIL OFL 1.1, em `assets/`).
