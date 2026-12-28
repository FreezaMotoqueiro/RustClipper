# Situação do projeto

Versão 0.2.0 com mudanças não lançadas, em 28/12/2026.

**Fase atual:** base completa e testada em ambiente virtual; falta validação em
hardware real.

**Última tarefa concluída:** instaladores, assinatura e publicação. As versões 0.1.0 e 0.2.0
saíram só como página, sem arquivos; a próxima é a 0.2.1.

**Depende do mantenedor:** criar a chave de assinatura, cadastrar os secrets e
lançar a 0.2.1 pelo botão **Nova versão** ([docs/SIGNING.md](docs/SIGNING.md)).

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
| Instalador e zip do Windows | [CONCLUÍDO E TESTADO] no executor do GitHub: instala, repara, grava 1024x768 a 30 fps com Media Foundation e desinstala, em silêncio e pelas telas. A janela do programa não foi conferida nele |
| Pacotes .deb e Arch | [CONCLUÍDO E TESTADO] no executor do GitHub: gerados e instalados |
| Pacote .rpm | [CONCLUÍDO E TESTADO] em contêiner do Fedora no GitHub |
| AppImage | [CONCLUÍDO E TESTADO] em ambiente virtual; em GPU, pendente |
| Atualização pela interface: AppImage, Arch, Debian/Ubuntu, Fedora, instalador e portátil do Windows | [CONCLUÍDO E TESTADO] com versões e chave de teste |
| AppImage no menu de aplicativos | [CONCLUÍDO E TESTADO] em ambiente virtual; no Plasma, pendente |
| Pedido de senha do Polkit no Plasma | [IMPLEMENTADO, VALIDAÇÃO PENDENTE] |
| `signing setup`, `signing status` e `release doctor` | [CONCLUÍDO E TESTADO] com chave descartável; `--configure-github` e o Windows, pendentes |
| `cargo xtask release` e script de publicação | [CONCLUÍDO E TESTADO] com repositório local e GitHub simulado |
| Workflow Publicação | [IMPLEMENTADO, VALIDAÇÃO PENDENTE]; falta a chave e uma tag real |
| Assinaturas Authenticode e GPG | [IMPLEMENTADO, VALIDAÇÃO PENDENTE]; testadas com chaves descartáveis, faltam as reais |
| Página de download | [IMPLEMENTADO, VALIDAÇÃO PENDENTE]; falta ligar o GitHub Pages |
| `rustclipper-bin` para o AUR | [PARCIAL]; modelo escrito, não testado nem publicado |
| Flatpak | [PARCIAL]; manifesto escrito, nunca compilado |
| Compilações diárias | não haverá; o canal Beta cobre o uso |
| HDR e 10 bits, corte inteligente, overlay, forma de onda | [PENDENTE] |
| Análise do Adrenalin e análise nativa com REA | [BLOQUEADO] sem Windows com Radeon nem analisador configurado |
| Comparação com OBS, Adrenalin e GPU Screen Recorder | [BLOQUEADO] sem GPU |

## Decisões

As principais estão em [docs/architecture.md](docs/architecture.md). A licença MIT
foi escolhida por ser compatível com todas as dependências ligadas ao programa; o
dono do repositório pode trocá-la.

## Problemas e próximos passos

[KNOWN_ISSUES.md](KNOWN_ISSUES.md) e [ROADMAP.md](ROADMAP.md).
