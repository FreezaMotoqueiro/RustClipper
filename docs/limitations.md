# Limitações

## Não implementado

- HDR e 10 bits. Conteúdo HDR é gravado como SDR, sem ajuste de tons próprio.
- Corte inteligente, que recodificaria só as pontas.
- Overlay dentro do jogo. Os avisos usam as notificações do sistema.
- Forma de onda do áudio no editor.
- Redução de ruído por IA no microfone. Há filtros comuns.
- Uso de GPU e memória de vídeo por processo na página Desempenho.
- Tratamento próprio para bloqueio de tela e suspensão.
- Flatpak e atualizações parciais: cada versão é baixada inteira.

## Impostas pelo sistema

- No Wayland só o usuário escolhe a tela, na janela do sistema. O modo região
  existe no Windows e no X11.
- Atalhos globais no Wayland dependem do portal GlobalShortcuts. KDE Plasma e
  GNOME recentes oferecem; outros ambientes podem não oferecer.
- Tela cheia exclusiva e conteúdo protegido podem sair pretos. O programa não
  contorna proteções nem injeta código em jogos.
- Quais codificadores existem depende da placa, do driver e da distribuição.

## De desempenho

- Sem codificação por hardware, a CPU faz tudo. Isso pesa em jogos.
- No X11 os quadros passam pela memória comum.
- Vários monitores separados usam um codificador cada.
