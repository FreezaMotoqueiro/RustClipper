# Situação do projeto

Versão 0.1.0, em 27/12/2026.

**Fase atual:** base completa e testada em ambiente virtual; falta validação em
hardware real.

**Última tarefa concluída:** pacotes, CI e verificação do instalador do Windows.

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
| Atalhos pelo portal e no Windows | [IMPLEMENTADO, VALIDAÇÃO PENDENTE] |
| Bandeja e notificações | [IMPLEMENTADO, VALIDAÇÃO PENDENTE] |
| Detecção de jogos e perfis | [IMPLEMENTADO, VALIDAÇÃO PENDENTE] |
| Assistente, páginas, galeria e player | [CONCLUÍDO E TESTADO] no X11 |
| Exportação rápida, precisa e GIF | [CONCLUÍDO E TESTADO] |
| Renomear, apagar e selecionar vários na galeria | [IMPLEMENTADO, VALIDAÇÃO PENDENTE] |
| Início automático | [IMPLEMENTADO, VALIDAÇÃO PENDENTE]; o arquivo é criado, reinício não testado |
| Limite de espaço e limpeza automática | [IMPLEMENTADO, VALIDAÇÃO PENDENTE] |
| Instalador e zip do Windows | [CONCLUÍDO E TESTADO] no executor do GitHub: instala, grava 1024x768 a 30 fps com Media Foundation e desinstala. A janela não foi aberta nele |
| Pacotes .deb e Arch | [CONCLUÍDO E TESTADO] no executor do GitHub: gerados e instalados |
| Pacote .rpm | [IMPLEMENTADO, VALIDAÇÃO PENDENTE] |
| HDR e 10 bits, corte inteligente, overlay, forma de onda | [PENDENTE] |
| AppImage e Flatpak | [PENDENTE] |
| Análise do Adrenalin e análise nativa com REA | [BLOQUEADO] sem Windows com Radeon nem analisador configurado |
| Comparação com OBS, Adrenalin e GPU Screen Recorder | [BLOQUEADO] sem GPU |

## Decisões

As principais estão em [docs/architecture.md](docs/architecture.md). A licença MIT
foi escolhida por ser compatível com todas as dependências ligadas ao programa; o
dono do repositório pode trocá-la.

## Problemas e próximos passos

[KNOWN_ISSUES.md](KNOWN_ISSUES.md) e [ROADMAP.md](ROADMAP.md).
