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

- Escuro demais                   --gain 1.5 (até 2.5 em vídeos muito escuros)
- Claro, sem detalhe              --contrast 2.2
- Escuro, sem detalhe             --contrast 1
- Pouco detalhe, rosto sem boca   --style braille, ou --cols 480 (letras menores)
- Letras pequenas demais          --cols 200
- Poucos contornos / demais       --edge 0.05 / --edge 0.2
- Assunto pequeno no quadro       --crop LARGURAxALTURA+X+Y (pixels do vídeo original)
- Cintilação                      --smooth 16
- Vídeo de outra proporção        --fit cover (padrão) corta as sobras; --fit contain deixa margens
- Tela diferente do maior monitor --size 2560x1440

`--cols` é aproximado: o programa ajusta para letras de tamanho inteiro que preencham a tela.
Em 1920x1080, 320, 384, 480 e 640 são exatos. Vale `compare --cols 320,480,640` para escolher.

Converter leva de segundos a poucos minutos, conforme a duração e a resolução.

## Saída e erros

- `--json` funciona em todos os comandos, exceto `guide` e `play`: um objeto ou lista em stdout.
- Erro: código de saída 1 (2 para argumento inválido) e mensagem em stderr. Com --json, os
  erros de código 1 saem em stderr como {"error": "..."}.
- Converter com um nome que já existe substitui o arquivo.
- A biblioteca fica em ~/.local/share/kaban. Para apagar um wallpaper, apague o arquivo.
- `start` substitui o wallpaper anterior do mesmo monitor e não volta sozinho após reiniciar.
  Para iniciar com a sessão, coloque `kaban play NOME -o MONITOR` no autostart do
  compositor.
