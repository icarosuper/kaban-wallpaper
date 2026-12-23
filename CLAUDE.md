# Kaban

CLI em Rust que converte vídeos e GIFs em ASCII colorido e os exibe como wallpaper animado no Wayland.
Repositório `kaban-wallpaper`, comando `kaban` (personagem de Kemono Friends).

- **Como usar o programa:** rode `kaban guide` (texto em `src/guide.md`). Não repita esse conteúdo aqui.
- **Por que as coisas são assim:** `docs/decisoes.md`. Leia antes de mudar formato, desenho ou Wayland.
- **O que já foi medido para gastar menos:** `docs/otimizacao.md`. Leia antes de tentar otimizar; anote cada teste novo,
  mesmo os que não derem certo.
- **O que falta:** `TODO.md`.

## Comandos

```sh
cargo test                # rápido, não precisa de Wayland nem de ffmpeg
cargo build --release     # medir desempenho só com --release
cargo fmt                 # antes de commitar (precisa de `rustup component add rustfmt`)
cargo install --path .    # atualiza o `kaban` do sistema
```

## Release

Suba a versão no `Cargo.toml`, commite e envie a tag `vX.Y.Z` igual a ela. O `.github/workflows/release.yml` testa,
compila com musl (binário estático) e publica. `scripts/package.sh` monta o pacote. O `install.sh` depende dos nomes
`kaban-linux-ARQUITETURA.tar.gz` e `.sha256`: não mude um sem o outro.

## Mapa

| Arquivo | Responsabilidade |
|---|---|
| `src/main.rs` | CLI: comandos, biblioteca, saída em texto e JSON |
| `src/convert.rs` | Lê o vídeo pelo ffmpeg, calcula a grade pela tela, `convert` e `compare` |
| `src/style.rs` | Os métodos (`--style`): escolhem caractere e cor de cada célula |
| `src/format.rs` | Leitura e escrita do `.asciiw` (formato descrito no topo) |
| `src/render.rs` | Desenha caracteres em pixels, na CPU |
| `src/wallpaper.rs` | Wayland: monitores, superfícies, ritmo dos quadros |
| `src/control.rs` | Segundo plano: `start`, `stop`, `status` |
| `src/memory.rs` | O que `start` e `stop` deixaram em cada monitor, para o `restore` |
| `src/autostart.rs` | `autostart`: serviço do systemd ou XDG autostart |
| `src/image.rs` | Imagens do `compare` e do `snapshot` |
| `src/guide.md` | Texto do `kaban guide` |

Fluxo: vídeo → ffmpeg → `style` → `format` (arquivo) → `render` → `wallpaper`.

## Regras

- **Gastar pouco é a razão de existir do projeto.** A exibição não pode abrir contexto de GPU, decodificar
  vídeo, nem guardar o arquivo todo na memória. Mudou `wallpaper.rs`, `render.rs` ou `format.rs`? Meça antes e
  depois (veja abaixo).
- **O usuário principal é um agente de IA.** Nenhum comando faz perguntas. Todo erro diz o que fazer. Comando novo
  tem `--json`, exemplo no `--help` e entrada no `src/guide.md`. Mudou uma opção? Atualize também o guia e o README.
- **Só CLI.** Sem interface gráfica.
- **Arquivos `.asciiw` vêm de terceiros:** tudo que é lido do cabeçalho ou do corpo precisa ser validado.
- Mudança incompatível no formato: aumente `VERSION` em `format.rs`.
- Ajuda, mensagens, comentários e commits em português; nomes no código, opções e chaves JSON em inglês.
- Commits no padrão `tipo: descrição` (`feat`, `fix`, `docs`, `chore`...).
- Não versionar vídeos, wallpapers convertidos nem imagens deles: têm direitos autorais.

## Conferir uma mudança

Mudança visual: gere imagem e **olhe** para ela. Teste passando não mostra imagem feia.

```sh
kaban compare VIDEO --at 5 -s contour,braille --cols 320,480 -o /tmp/c.png
kaban snapshot NOME /tmp/q.png --frame 60
```

Desempenho, com o wallpaper rodando:

```sh
nvidia-smi                                          # o kaban não pode aparecer na lista
awk '/^Pss:/' /proc/$(pgrep -f 'kaban play')/smaps_rollup
WAYLAND_DEBUG=1 timeout 6 kaban play NOME -o MONITOR 2>&1 | grep -c 'commit'   # ~ fps × 6
```

Referência (Nozomi, 1080p, 30 fps, 23/12/2026): 0 MB de VRAM no processo, ~10 MB a mais no niri, ~17 MB de RAM
e 1 a 3% de um núcleo.

`start` substitui o wallpaper que o usuário está usando: ao terminar um teste, deixe como estava (`kaban status`).
