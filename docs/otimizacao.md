# Otimizações testadas

Leia antes de tentar deixar a exibição mais leve: aqui está o que já foi medido, inclusive o que **não** funcionou.
Testou algo novo? Anote aqui, mesmo que o resultado seja ruim.

Medições de 23/12/2026 no niri, em 30 fps, com os vídeos Nozomi e Hikari. Outro compositor pode dar outro resultado.

| Ideia | Resultado | Situação |
|---|---|---|
| Não deixar a fonte ocupando memória | 5 a 6,5 MB a menos por processo | **Feito** |
| Guardar só as células que mudaram | Arquivo 25 a 31% menor, ~8% menos CPU do kaban | **Feito** (formato v2) |
| Juntar linhas vizinhas no dano | Ganho no niri perto do ruído | Não fazer sem medir melhor |
| Dividir o dano em retângulos menores | O niri gasta mais | Descartado |
| Compressão mais forte | Só 3 a 8% menor, com custo na exibição ou na conversão | Descartado |
| Um buffer só | A animação para | Descartado |
| Desenhar na GPU | Traz de volta o gasto de VRAM | Descartado (ver `decisoes.md`) |

## Feito: não deixar a fonte ocupando memória

Abrir a fonte lê todos os caracteres dela e usa uns 6 MB. A memória era liberada, mas a glibc a guardava enquanto o
wallpaper rodasse. Agora (`atlas`, em `render.rs`):

- a fonte só é aberta se algum caractere precisar dela; espaço, braille e blocos não precisam;
- depois de usar a fonte, `malloc_trim` devolve a memória. Só existe na glibc.

| Pss em 1080p | Antes | Depois |
|---|---|---|
| Nozomi, 320 colunas, `brightness` | 21,7 MB | 16,8 MB |
| Nozomi, 480 colunas, `braille` | 23,5 MB | 17,0 MB |

O binário musl das releases não tem `malloc_trim` e não precisa: ficou com memória igual ou menor que a da glibc nos
dois casos. As imagens do `snapshot` saem idênticas às de antes.

Do que sobra, cerca de 8 MB são os dois buffers da tela (16 MB, divididos com o niri na conta do Pss) e uns 4 MB
aparecem ao longo da leitura, provavelmente a janela do zstd (`WINDOW_LOG`). Não testamos uma janela menor.

## Feito: guardar só as células que mudaram

No formato v1, cada quadro gravava a grade inteira em XOR, quase toda zeros, porque só 3 a 6% das células mudam. A ideia veio do
[mojie](https://github.com/notwld/mojie), que grava só os trechos alterados, sem zstd. Testamos quatro formas, todas com
o mesmo zstd (nível 15) e os vídeos inteiros:

| Arquivo | v1 | Por trecho | Planos | **Planos + XOR** | Planos sem juntar |
|---|---|---|---|---|---|
| nozomi (320) | 19,8 MB | -19% | -17% | **-31%** | -21% |
| nozomi-contour-480 | 39,9 MB | -23% | -20% | **-25%** | -23% |
| nozomi-braille-320 | 20,0 MB | -16% | -13% | **-29%** | -16% |
| nozomi-braille-480 | 50,4 MB | -13% | -12% | **-27%** | -15% |
| nozomi-braille-640 | 85,5 MB | -13% | -12% | **-26%** | -15% |
| hikari (320) | 32,3 MB | -16% | -13% | **-30%** | -18% |
| hikari-braille-480 | 77,9 MB | -16% | -11% | **-27%** | -14% |

Adotamos "planos + XOR", descrito no topo de `format.rs`. Em 8 arquivos, todos os quadros saíram iguais aos do v1,
inclusive na repetição:

- **Leitura:** de 0,088 para 0,052 ms por quadro (nozomi-braille-480).
- **CPU do kaban, exibindo:** de 1,49% para 1,37% de um núcleo (média de 3 rodadas de 7 s, alternadas; as faixas quase
  se encostam), medida no protótipo.
- **Memória:** igual (+0,2 MB).

O ganho que importa é o tamanho do arquivo. O programa não lê o v1: a troca veio antes da primeira release, e os
arquivos que existiam foram regravados, sem perda.

## Descartado: compressão mais forte

O `.asciiw` já é comprimido com zstd nível 15 e janela de 4 MB. Recomprimindo o corpo do arquivo:

| Compressão | nozomi (320) | hikari-braille-480 | Custo |
|---|---|---|---|
| Sem compressão | 25,1 MB | 90,8 MB | |
| **Atual: zstd 15, janela de 4 MB** | **13,8 MB** | **57,1 MB** | |
| zstd 19, mesma janela | -3% | -3% | conversão mais lenta |
| zstd 22, mesma janela | -3% | -3% | conversão ainda mais lenta |
| zstd 22, janela de 128 MB | -4% | -6% | até 128 MB de RAM na exibição |
| xz 6 | -7% | -8% | ~11 vezes mais CPU para ler |

O que ainda reduz bastante é ter menos dados: menos colunas, menos fps ou `--smooth` maior, todos com perda visual.
O Hikari ocupa 23 MB com 320 colunas em `brightness` e 57 MB com 480 em `braille`.

## Descartado: um buffer só

Economizaria 8 MB por monitor, e o niri parecia devolver o buffer em 1 a 2 ms. Mas ele devolve o **anterior**, e só
depois de receber o próximo. Com um só, o kaban espera para sempre e a animação para (0% de CPU, o que engana na medição).
Só serviria para imagem parada, criando o segundo buffer apenas quando houver animação. Não foi feito.

## Dano: um retângulo por linha é um bom meio-termo

Só 3 a 6% das células mudam, mas o dano declarado cobre 54 a 65% da tela, porque cada linha vai da primeira à última
célula alterada. As alternativas, em Nozomi braille 480:

| Dano | Retângulos por quadro | Área | CPU do niri |
|---|---|---|---|
| Atual: um por linha | até 1 por linha | 65% | ~10,9% |
| Dividir onde há mais de 32 células iguais | ~810 | 16% | ~14% |
| Juntar linhas vizinhas (como o mojie) | ~2 | não medida | ~9,8% |

O niri inteiro, sem o kaban do teste, gastava ~8%. A área menor não compensa: o número de retângulos pesa mais. Juntar
deu ~1 ponto a menos na média de 5 rodadas de 7 a 8 s, mas elas variaram de 9,0 a 11,6%, contra 10,0 a 12,3% do atual.
Para decidir, faltam rodadas mais longas com a área de trabalho parada.

## Custo da cor atrás das letras

Nozomi braille 480, 30 fps, 1280x768, CPU de um núcleo (médias de 2 a 3 medidas de 8 a 10 s, com ruído de ~0,1 ponto):

| Programa | Sem cor atrás | Com `--bg 0.3` |
|---|---|---|
| Antes da opção | 1,26% e 1,37% | não havia |
| Primeira versão: quatro multiplicações por pixel | 1,50% | 1,47% |
| Atual: duas, com o resto calculado por célula | 1,44% | 1,44% |

Ou seja, ~0,1 ponto a mais, com ou sem a cor. A imagem é idêntica nas duas versões, e o arquivo fica do mesmo tamanho.

## Como medir

- **Memória:** `Pss` e `Pss_Anon` em `/proc/PID/smaps_rollup`. Compare no mesmo monitor: os buffers dependem do tamanho.
- **CPU do kaban:** primeiro campo de `/proc/PID/schedstat` (nanossegundos). O `/proc/PID/stat` conta de 10 em 10 ms, pouco
  preciso para um gasto de 1%.
- **CPU do niri:** meça também sem o teste, alterne as versões (A B B A) e repita. O ruído passa de 1 ponto.
- **Confirme que está animando** contando os `commit` (comando no `CLAUDE.md`): parado também gasta pouco.
- `kaban play ARQUIVO -o MONITOR` em um monitor sem kaban não mexe no que o `restore` guarda.
