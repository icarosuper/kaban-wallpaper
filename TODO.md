# TODO

- [ ] Publicar: tornar o repositório público e enviar a tag `v0.1.0`. O `install.sh` só funciona depois disso.
- [ ] `kaban-wallpaper-bin` no AUR, com o binário da release.
- [ ] Imagens de exemplo sem direitos autorais.
- [ ] Testar em outros compositores (Hyprland, Sway, KDE). Até agora, só niri.
- [ ] Comparar com o [mojie](https://github.com/notwld/mojie), que tem proposta parecida.
- [ ] Verificar se o comando `kaban` conflita com o [kaban-board](https://github.com/kaban-board/kaban).
- [ ] Braille em 480 colunas e 1080p mostra linhas horizontais: a célula tem 5 pixels para 4 fileiras de pontos.
- [ ] Monitores girados e escala fracionária. Fazer depois de publicar, com os testes em outros compositores. O mojie usa
  `wp_viewporter`, que deixa o compositor ajustar o tamanho, mas pode borrar as letras.

## Para ponderar

- [ ] Interpolar quadros para passar do fps original, útil só em vídeos e GIFs de fps baixo (10 a 15). O `minterpolate` do
  ffmpeg funciona, mas levou 1min11 para 6 s em 1080p, de 30 para 60 fps, e pode deformar traços (qualidade não avaliada).
  Dá para fazer hoje sem mudar o kaban, interpolando no ffmpeg antes do `convert`.
- [ ] Desenhar na GPU como opção, desligada por padrão. Primeiro passo: medir o kaban atual em 4K a 60 fps, porque em 1080p
  ele gasta só 1,4 a 2% de um núcleo. Só valeria para 4K, muitos monitores a 60 fps ou efeitos de tela inteira (brilho,
  transições). Custos: VRAM no processo (76 MB no asciimural, com três telas), dois desenhos que precisam dar a mesma
  imagem e drivers carregados do sistema, o que complica o binário estático.
- [ ] Remover contornos isolados: manter só traços com ao menos dois vizinhos alinhados, como o glyphcast. É barato, mas só
  afeta `contour` e `lines`. Fazer se aparecer sujeira nesses estilos.
- [ ] Lista com troca automática. Hoje dá para fazer com um timer chamando `kaban start`; só colocar no programa se pedirem.
- [ ] Cores do tema: aproximar cada cor da paleta do sistema (a do DMS, por exemplo). A cor fica gravada na conversão, então
  trocar de tema exige converter de novo.
- [ ] Escolher a letra pelo formato (`--style shape`), comparando regiões da célula com o desenho de cada letra
  ([explicação](https://alexharri.com/blog/ascii-rendering)). Trabalhoso, e o braille já resolve bem o detalhe fino.
- [ ] Transição entre wallpapers, com as letras embaralhando até formar a nova imagem. Bonita, mas dura um segundo e complica
  a troca, que hoje é só fechar um processo e abrir outro.
