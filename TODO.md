# TODO

- [ ] Publicar: tornar o repositório público e enviar a tag `v0.1.0`. O `install.sh` só funciona depois disso.
- [ ] `kaban-wallpaper-bin` no AUR, com o binário da release.
- [ ] Imagens de exemplo sem direitos autorais.
- [ ] Testar em outros compositores (Hyprland, Sway, KDE). Até agora, só niri.
- [ ] Comparar com o [mojie](https://github.com/notwld/mojie), que tem proposta parecida.
- [ ] Verificar se o comando `kaban` conflita com o [kaban-board](https://github.com/kaban-board/kaban).
- [ ] Braille em 480 colunas e 1080p mostra linhas horizontais: a célula tem 5 pixels para 4 fileiras de pontos.
- [ ] Monitores girados e escala fracionária.

## Para ponderar

- [ ] Interpolar quadros para passar do fps original, útil só em vídeos e GIFs de fps baixo (10 a 15). O `minterpolate` do
  ffmpeg funciona, mas levou 1min11 para 6 s em 1080p, de 30 para 60 fps, e pode deformar traços (qualidade não avaliada).
  Dá para fazer hoje sem mudar o kaban, interpolando no ffmpeg antes do `convert`.
- [ ] Desenhar na GPU como opção, desligada por padrão. Primeiro passo: medir o kaban atual em 4K a 60 fps, porque em 1080p
  ele gasta só 1,4 a 2% de um núcleo. Só valeria para 4K, muitos monitores a 60 fps ou efeitos de tela inteira (brilho,
  transições). Custos: VRAM no processo (76 MB no asciimural, com três telas), dois desenhos que precisam dar a mesma
  imagem e drivers carregados do sistema, o que complica o binário estático.
