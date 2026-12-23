# Decisões

## Desenhar na CPU, com memória compartilhada

O projeto nasceu porque dois wallpapers do Wallpaper Engine ocupavam cerca de 2 GB de VRAM e faltava memória para
jogar. Medido com um vídeo 4K a 60 fps: 992 MB decodificando na GPU e 299 MB na CPU. O resto era o contexto gráfico
e o player. Por isso o Kaban não usa OpenGL nem Vulkan: entrega pixels prontos por `wl_shm`.

## Guardar caracteres, não imagens

Um GIF ou MP4 com as letras desenhadas traria de volta o player e a decodificação. O `.asciiw` guarda, por célula, um
caractere (1 byte) e uma cor (RGB565, 2 bytes). Cada quadro guarda só as células que mudaram, em XOR com
o anterior, tudo em um fluxo zstd (medições em `otimizacao.md`).
A leitura em fluxo mantém um só quadro na memória; o preço é não poder pular para um ponto do vídeo.

## Redesenhar só o que mudou

São dois buffers, e cada um lembra o que tem desenhado. O `--smooth` ignora variações pequenas de cor na conversão, o que
reduz a cintilação, o tamanho do arquivo e a CPU.

## Pausar com o compositor

Um quadro só é produzido depois que o compositor pede o próximo (`wl_surface.frame`). Se ele parar de pedir,
o programa dorme. Na volta, não tenta recuperar o atraso.

## Grade calculada pela tela, com células inteiras

Letras com tamanho fracionário dariam padrões irregulares, visíveis no braille e nos blocos. Então `--cols` é
aproximado: a largura da célula é arredondada e colunas e linhas são recalculadas para cobrir a tela. O que passar
da borda (menos de uma célula) é cortado. Em outra tela, o arquivo é ajustado e pode ter margens.

## Contorno por tensor de estrutura

Traço de anime é fino e tem duas bordas de sentidos opostos, que se cancelariam em uma média do gradiente. A soma dos
produtos do gradiente (tensor) não se cancela. Depois, só a célula mais forte na direção do gradiente vira contorno.

## Tom automático só clareia

O programa mede o brilho do vídeo inteiro uma vez, então o tom não oscila entre cenas e um teste com `--start` sai igual ao
resultado final. Mede pelos quadros-chave, que custam pouco para ler; GIFs e vídeos curtos têm poucos, e aí lê os
primeiros 2 minutos a 2 quadros por segundo.

A primeira versão também esticava o contraste de vídeos claros, como fazem outros programas. Em Nozomi isso apagou o
quepe e a roupa. Por isso os claros usam o contraste fixo de 1.6.

## Cor atrás das letras

Letras cobrem só parte da célula, e o resto preto escurece e apaga as cores. O fundo de cada célula recebe 30% da cor da
letra (`--bg`). É calculado ao desenhar: o arquivo guarda só a proporção, no cabeçalho. Em `lines` e com `--mono` o padrão
é 0, porque o fundo vazio é o estilo de um e o outro ficaria com o fundo todo igual.

## Caracteres medidos pela tinta

Cada tom usa o caractere cuja área desenhada, naquele tamanho de célula, mais se aproxima dele. Os degraus ficam uniformes e
o `--ramp` aceita qualquer ordem; antes, uma lista fora de ordem trocava claros e escuros.

## Braille e blocos desenhados pelo programa

Não dependem da fonte e preenchem a célula inteira.

## Travas em vez de arquivos de PID

Cada `play` mantém travado (`flock`) um arquivo por monitor em `$XDG_RUNTIME_DIR/kaban`. A trava some com o processo,
mesmo se ele cair, então `status` nunca mostra algo que já morreu.

## Início com a sessão pelo `restore`

O serviço não sabe nomes de wallpaper nem de monitor: só roda `kaban restore`, que lê o que o último `start` deixou em
`~/.local/state/kaban/wallpapers.json`. Trocar de wallpaper não exige mexer no serviço. O próprio programa gera o arquivo
do serviço, então funciona igual em qualquer forma de instalar.

O serviço é `oneshot` com `RemainAfterExit`: sem isso, o systemd encerraria os `play` assim que o `restore` terminasse.
Pelo mesmo motivo, o `restore` só devolve erro se nenhum wallpaper abriu.

## Sem X11

Seria um segundo backend inteiro, sem um equivalente direto ao pedido de quadro do Wayland, que é o que permite dormir
quando a tela está oculta.
