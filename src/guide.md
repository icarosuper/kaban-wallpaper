# kaban: guia para agentes de IA

O programa converte vídeo, GIF ou imagem em ASCII colorido (arquivo .asciiw) e o exibe como
wallpaper animado no Wayland. Nenhum comando faz perguntas. Só `play` fica em execução; use `start`.

## Passo a passo

1. Veja os monitores:             kaban monitors --json
2. Compare os métodos:            kaban compare VIDEO --at 5 -o /tmp/comparacao.png
   Abra a imagem e escolha com o usuário. Escolha um momento (--at) representativo do vídeo.
3. Teste ajustes num trecho:      kaban convert VIDEO -n teste --start 5 --duration 2 --style contour
   e confira:                     kaban snapshot teste /tmp/quadro.png
4. Converta o vídeo inteiro:      kaban convert VIDEO -n NOME --style contour
5. Exiba:                         kaban start NOME -o DP-3
6. Confirme:                      kaban status --json

## Métodos (--style)

- brightness  Clássico, caractere mais cheio onde é mais claro. Bom para fundo escuro.
- contour     Contornos sobre preenchimento escurecido. Bom para anime e desenho.
- lines       Só os contornos, minimalista. Fundo quase todo vazio.
- blocks      Blocos cheios, aparência de pixel art. O mais claro e fiel às cores.
- braille     Pontos, o que mostra mais detalhe.

## Se o resultado ficou ruim

- Escuro demais                   --gain 1.5 (soma-se ao tom automático)
- Claro, sem detalhe              --contrast 2.2
- Escuro, sem detalhe             --contrast 0.5
- Cores apagadas                  --bg 0.5 (mais cor atrás das letras)
- Pouca cara de terminal          --bg 0 (letras sobre fundo liso)
- Pouco detalhe, rosto sem boca   --style braille, ou --cols 480 (letras menores)
- Letras pequenas demais          --cols 200
- Poucos contornos / demais       --edge 0.05 / --edge 0.2
- Assunto pequeno no quadro       --crop LARGURAxALTURA+X+Y (pixels do vídeo original)
- Cintilação                      --smooth 16
- Vídeo de outra proporção        --fit cover (padrão) corta as sobras; --fit contain deixa margens
- Tela diferente do maior monitor --size 2560x1440

O tom é automático: o programa mede o vídeo inteiro e clareia os escuros. A saída do `convert` traz o
`contrast` usado; passe outro em --contrast para ajustar a partir dele. --contrast desliga a medição.

`--bg` é 0.3 por padrão, mas 0 em `lines` e com --mono. `--background` é outra coisa: a cor lisa do fundo.

`--ramp "LETRAS"` troca os caracteres de brightness, contour e blocks. A ordem não importa. Inclua um
espaço para as áreas escuras ficarem vazias.

`--cols` é aproximado: o programa ajusta para letras de tamanho inteiro que preencham a tela.
Em 1920x1080, 320, 384, 480 e 640 são exatos. Vale `compare --cols 320,480,640` para escolher.

Converter leva de segundos a poucos minutos, conforme a duração e a resolução.

## Saída e erros

- `--json` funciona em todos os comandos, exceto `guide` e `play`: um objeto ou lista em stdout.
- Erro: código de saída 1 (2 para argumento inválido) e mensagem em stderr. Com --json, os
  erros de código 1 saem em stderr como {"error": "..."}.
- Converter com um nome que já existe substitui o arquivo.
- A biblioteca fica em ~/.local/share/kaban. Para apagar um wallpaper, apague o arquivo.
- `start` substitui o wallpaper anterior do mesmo monitor. Se um `start` usou vários monitores
  (-o A -o B), trocar ou tirar um deles libera todos.

## Iniciar com a sessão

- Ative uma vez:   kaban autostart enable
- Confira:         kaban autostart status --json   ("restores" = o que será reaberto)
- Desative:        kaban autostart disable

Volta o que estava no último `start` de cada monitor; `stop` faz esquecer, `play` não conta.
O padrão é um serviço de usuário do systemd; onde ele não controla a sessão gráfica, um arquivo
em ~/.config/autostart (`--provider xdg`). Em compositor sem nenhum dos dois, ponha
`kaban restore` no autostart dele. Rode `enable` de novo se o executável mudar de pasta.

## Overview do niri

Por padrão, o wallpaper aparece em miniatura em cada área de trabalho. Para ele ficar parado e inteiro
atrás de todas, o usuário pode pôr isto na config do niri (25.05 ou mais novo; confira com `niri validate`):

    layer-rule {
        match namespace="^kaban$"
        place-within-backdrop true
    }
    layout {
        background-color "transparent"
    }

Se já houver um bloco `layout`, coloque nele só a linha `background-color`.
