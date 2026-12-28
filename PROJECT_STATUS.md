# Situação do projeto

Versão 0.2.1, publicada em 28/12/2026.

**Fase atual:** base completa e testada em ambiente virtual; falta validação em
hardware real.

**Última tarefa concluída:** avisos por cima da tela, captura de área e correções do editor e
da galeria, ainda não lançados.

**Depende do mantenedor:** testar em um computador com placa de vídeo e publicar a próxima versão.

## Significado dos estados

- **[CONCLUÍDO E TESTADO]**: executado de ponta a ponta no ambiente descrito em
  [TEST_RESULTS.md](TEST_RESULTS.md), sem GPU.
- **[IMPLEMENTADO, VALIDAÇÃO PENDENTE]**: o código existe e compila, mas não foi
  exercitado no cenário real.
- **[PARCIAL]**, **[PENDENTE]** e **[BLOQUEADO]**: como o nome diz.

## Funcionalidades

| Funcionalidade | Estado |
|---|---|
| Replay com histórico parcial, salvamentos sobrepostos, RAM, disco e híbrido | [CONCLUÍDO E TESTADO] |
| Replay de 5 e 15 minutos em tempo real | [IMPLEMENTADO, VALIDAÇÃO PENDENTE] |
| Gravação, pausa, gravação junto com o replay | [CONCLUÍDO E TESTADO] |
| Recuperação depois de queda do processo | [CONCLUÍDO E TESTADO] |
| Queda e volta do servidor de áudio | [CONCLUÍDO E TESTADO] |
| Monitor, três monitores separados, combinados, região e janela no X11 | [CONCLUÍDO E TESTADO] |
| Wayland pelo portal, memória comum (sway) | [CONCLUÍDO E TESTADO] |
| Wayland no KDE Plasma com DMA-BUF | [IMPLEMENTADO, VALIDAÇÃO PENDENTE] |
| Codificação pela CPU (x264) | [CONCLUÍDO E TESTADO] |
| VA-API, AMF, NVENC e Quick Sync | [IMPLEMENTADO, VALIDAÇÃO PENDENTE] |
| Áudio do sistema | [CONCLUÍDO E TESTADO] |
| Microfone físico, áudio por aplicativo, filtros, apertar para falar | [IMPLEMENTADO, VALIDAÇÃO PENDENTE] |
| Atalhos globais no X11 | [CONCLUÍDO E TESTADO] |
| Atalhos no KDE Plasma pelo KGlobalAccel, reconexão, conflitos e prioridade | [CONCLUÍDO E TESTADO] no KWin 6.6 sem monitor; Plasma em computador real, pendente |
| Atalhos pelo portal | registro e reconexão testados com o portal do KDE; GNOME, Hyprland e Flatpak pendentes |
| Atalhos no Windows | [IMPLEMENTADO, VALIDAÇÃO PENDENTE] |
| Bandeja | [IMPLEMENTADO, VALIDAÇÃO PENDENTE] |
| Avisos por cima da tela no X11, no sway e no KWin sem monitor | [IMPLEMENTADO E TESTADO] |
| Avisos por cima da tela no Plasma em computador real e sobre jogos | [IMPLEMENTADO, VALIDAÇÃO PENDENTE] |
| Captura de tela com e sem replay, por monitor e de área, X11 e sway | [IMPLEMENTADO E TESTADO] |
| Captura de tela no Plasma e com escala fracionada | [IMPLEMENTADO, VALIDAÇÃO PENDENTE] |
| Abrir qualquer gravação no editor na primeira vez | [CORRIGIDO E TESTADO] |
| Lixeira, exclusão permanente e atalhos da galeria | [IMPLEMENTADO E TESTADO] |
| Detecção de jogos e perfis | [IMPLEMENTADO, VALIDAÇÃO PENDENTE] |
| Interface nova: navegação, Gravar, galeria, player, editor, assistente | [CONCLUÍDO E TESTADO] no X11 virtual; Plasma, Wayland e Windows pendentes |
| Mixer: medidores, ganho, silêncio, sincronia com os controles rápidos | [CONCLUÍDO E TESTADO] com PulseAudio e fontes de teste |
| Mixer com áudio por aplicativo (PipeWire) | [IMPLEMENTADO, VALIDAÇÃO PENDENTE] |
| Prévia antes e durante a captura | [CONCLUÍDO E TESTADO] no X11 sem GPU; com texturas da placa e portal, pendente |
| Exportação rápida, precisa e GIF | [CONCLUÍDO E TESTADO] |
| Mover vários na galeria | [IMPLEMENTADO, VALIDAÇÃO PENDENTE] |
| Início automático | [IMPLEMENTADO, VALIDAÇÃO PENDENTE]; o arquivo é criado, reinício não testado |
| Limite de espaço e limpeza automática | [IMPLEMENTADO, VALIDAÇÃO PENDENTE] |
| Instalador e zip do Windows | [CONCLUÍDO E TESTADO] no executor do GitHub: instala, repara, grava 1024x768 a 30 fps com Media Foundation e desinstala, em silêncio e pelas telas. A janela do programa não foi conferida nele |
| Pacotes .deb e Arch | [CONCLUÍDO E TESTADO] no executor do GitHub: gerados e instalados |
| Pacote .rpm | [CONCLUÍDO E TESTADO] em contêiner do Fedora no GitHub |
| AppImage | [CONCLUÍDO E TESTADO] em ambiente virtual; em GPU, pendente |
| Atualização pela interface: AppImage, Arch, Debian/Ubuntu, Fedora, instalador e portátil do Windows | [CONCLUÍDO E TESTADO] com versões e chave de teste; entre duas versões oficiais, pendente |
| AppImage no menu de aplicativos | [CONCLUÍDO E TESTADO] em ambiente virtual; no Plasma, pendente |
| Pedido de senha do Polkit no Plasma | [IMPLEMENTADO, VALIDAÇÃO PENDENTE] |
| `signing setup`, `signing status` e `release doctor` | [CONCLUÍDO E TESTADO] com chave descartável; chave real criada e cadastrada pelo Windows |
| `cargo xtask release` e script de publicação | [CONCLUÍDO E TESTADO] com GitHub simulado e na 0.2.1 |
| Workflows Nova versão e Publicação | [CONCLUÍDO E TESTADO] na [0.2.1](https://github.com/FreezaMotoqueiro/RustClipper/releases/tag/v0.2.1) |
| Assinaturas Authenticode e GPG | [IMPLEMENTADO, VALIDAÇÃO PENDENTE]; testadas com chaves descartáveis, faltam as reais |
| Página de download | [IMPLEMENTADO, VALIDAÇÃO PENDENTE]; falta ligar o GitHub Pages |
| `rustclipper-bin` para o AUR | [PARCIAL]; modelo escrito, não testado nem publicado |
| Flatpak | [PARCIAL]; manifesto escrito, nunca compilado |
| Compilações diárias | não haverá; o canal Beta cobre o uso |
| HDR e 10 bits, corte inteligente, forma de onda | [PENDENTE] |
| Análise do Adrenalin e análise nativa com REA | [BLOQUEADO] sem Windows com Radeon nem analisador configurado |
| Comparação com OBS, Adrenalin e GPU Screen Recorder | [BLOQUEADO] sem GPU |

## Decisões

As principais estão em [docs/architecture.md](docs/architecture.md). A licença MIT
foi escolhida por ser compatível com todas as dependências ligadas ao programa; o
dono do repositório pode trocá-la.

## Problemas e próximos passos

[KNOWN_ISSUES.md](KNOWN_ISSUES.md) e [ROADMAP.md](ROADMAP.md).
