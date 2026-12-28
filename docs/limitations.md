# Limitações

## Não implementado

- HDR e 10 bits. Conteúdo HDR é gravado como SDR, sem ajuste de tons próprio.
- Corte inteligente, que recodificaria só as pontas.
- Painel de controle dentro do jogo. Só os avisos aparecem por cima da tela.
- Botões nos avisos próprios, que não recebem cliques. As notificações do sistema oferecem abrir o
  arquivo e a pasta.
- Forma de onda do áudio no editor.
- Redução de ruído por IA no microfone. Há filtros comuns.
- Arrastar um clipe da galeria para outro programa.
- Atalhos diferentes por jogo.
- Uso de GPU e memória de vídeo por processo na página Desempenho.
- Tratamento próprio para bloqueio de tela e suspensão.
- Flatpak e atualizações parciais: cada versão é baixada inteira.

## Impostas pelo sistema

- No Wayland só o usuário escolhe a tela, na janela do sistema. O modo região
  existe no Windows e no X11.
- Atalhos globais no Wayland dependem do ambiente. No KDE Plasma o RustClipper usa o
  KGlobalAccel. Nos outros e no Flatpak usa o portal GlobalShortcuts, que o GNOME e o Hyprland
  recentes oferecem e outros podem não oferecer.
- Só no KDE Plasma uma tecla de outro programa pode ser entregue ao RustClipper. Bloqueio de
  tela, energia, acessibilidade e atalhos que o próprio compositor não libera continuam do sistema.
- Falar enquanto pressiona não funciona com uma tecla tirada de outro programa: o KDE avisa
  quando ela desce, mas não quando sobe.
- Se o RustClipper for desinstalado sem devolver uma tecla, ela para de funcionar até ser
  configurada de novo em Configurações do Sistema > Atalhos.
- No Wayland os avisos próprios usam o protocolo `wlr-layer-shell`, que o KDE Plasma, o sway e o
  Hyprland têm. O GNOME não tem, e lá são usadas as notificações do sistema, que ele e o Plasma
  podem silenciar em tela cheia.
- No Linux não há como tirar o aviso da gravação. No Windows há, a partir da versão 2004 do
  Windows 10.
- No Windows, nada aparece por cima de um jogo em tela cheia exclusiva. Use janela sem bordas.
- No Wayland, a captura de tela sem replay nem gravação depende do sistema, que pode pedir
  permissão. A seleção de área aparece em um monitor só, e o RustClipper não sabe onde uma tela
  está quando o portal não informa.
- Tela cheia exclusiva e conteúdo protegido podem sair pretos. O programa não
  contorna proteções nem injeta código em jogos.
- Quais codificadores existem depende da placa, do driver e da distribuição.

- No Wayland a prévia sem captura só aparece depois de você escolher a tela no sistema.
- A lista de aplicativos com áudio depende do PipeWire no Linux.
- Se a janela do RustClipper estiver no monitor capturado, ela aparece na prévia.

## De desempenho

- Sem codificação por hardware, a CPU faz tudo. Isso pesa em jogos.
- No X11 os quadros passam pela memória comum.
- Sem placa de vídeo, a janela com a prévia aberta também é desenhada pela CPU. Use o
  detalhe Econômico ou desligue a prévia.
- Se o codificador não alcança o FPS pedido, quadros são descartados para o atraso não
  crescer, e o arquivo fica com menos quadros por segundo.
- Vários monitores separados usam um codificador cada.
