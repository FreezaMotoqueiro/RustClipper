# Arquitetura

O mesmo executável roda em dois papéis:

- **Processo de captura** (`rustclipper daemon`): captura, codifica, guarda o
  replay, grava, detecta jogos, cuida de atalhos e da bandeja. Continua quando a
  janela é fechada.
- **Interface** (`rustclipper open`): janela, galeria, player, editor e
  exportações. Uma falha nela não interrompe a captura.

Eles conversam por um soquete local (Unix) ou named pipe (Windows).

```
fonte ─► conversão ─► codificador ─► pacotes ─┬─► buffer do replay ─► salvar
áudio ─► mixagem  ─► codificador ─► pacotes ─┘└─► gravação (.rcpart.mkv ─► final)
```

O vídeo é codificado **uma vez**. O replay e a gravação consomem os mesmos
pacotes, e salvar um replay só copia pacotes para um contêiner.

A interface pede ao processo de captura a prévia e os medidores por conexões próprias,
só enquanto os mostra. Sem captura ativa, o mesmo processo abre a fonte e o áudio em baixo
custo, sem codificar, e fecha tudo antes de uma captura começar.

| Crate | Responsabilidade |
|---|---|
| `rustclipper-core` | configurações, buffer do replay, linha do tempo, nomes, idiomas; sem E/S de mídia |
| `rustclipper-media` | GStreamer: captura, codificadores, áudio, gravação, exportação, GIF, player |
| `rustclipper-platform` | monitores, janelas, portal, atalhos, bandeja, jogos, início automático |
| `rustclipper-library` | biblioteca de mídia em SQLite |
| `rustclipper-engine` | estado do processo de captura e comunicação local |
| `rustclipper-ui` | interface egui: `nav.rs` (topo), `theme/` (cores, ícones, controles), `components/` (prévia, mixer, clipes), `pages/` |
| `rustclipper-updater` | consulta, assinatura, download e troca de versão ([detalhes](docs/UPDATER.md)) |
| `rustclipper-update-helper` | processo auxiliar que troca os arquivos com o programa fechado |
| `rustclipper-app` | executável e linha de comando |
| `xtask` | versões, manifesto, assinatura e publicação ([detalhes](docs/RELEASE.md)) |

Decisões, fluxos e motivos: [docs/architecture.md](docs/architecture.md).

## Atalhos globais

Uma thread em `rustclipper-platform/src/hotkeys/` é dona dos registros:

| Ambiente | Registro |
|---|---|
| KDE Plasma no Wayland | KGlobalAccel pelo D-Bus |
| outros no Wayland e Flatpak | portal GlobalShortcuts |
| X11 e Windows | registro nativo |

Só um deles é usado por vez. Ela espera eventos, sem consultas periódicas, e refaz o registro
quando o serviço reaparece no D-Bus. O que o RustClipper pediu ao KDE fica em
`kde-hotkeys.json`, na pasta de estado, para distinguir uma mudança feita nas telas do KDE.

Uma tecla tirada de outro programa chega por `rustclipper hotkeys dispatch AÇÃO`, que o KDE
executa. O comando oferece a ação pelo canal local, com prazo de 1 s e um identificador único.
Sem aceite, pede ao KDE a ação original. Depois do prazo o processo de captura recusa o pedido,
então nunca acontecem as duas.
