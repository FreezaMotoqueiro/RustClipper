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

| Crate | Responsabilidade |
|---|---|
| `rustclipper-core` | configurações, buffer do replay, linha do tempo, nomes, idiomas; sem E/S de mídia |
| `rustclipper-media` | GStreamer: captura, codificadores, áudio, gravação, exportação, GIF, player |
| `rustclipper-platform` | monitores, janelas, portal, atalhos, bandeja, jogos, início automático |
| `rustclipper-library` | biblioteca de mídia em SQLite |
| `rustclipper-engine` | estado do processo de captura e comunicação local |
| `rustclipper-ui` | interface egui |
| `rustclipper-updater` | consulta, assinatura, download e troca de versão ([detalhes](docs/UPDATER.md)) |
| `rustclipper-update-helper` | processo auxiliar que troca os arquivos com o programa fechado |
| `rustclipper-app` | executável e linha de comando |
| `xtask` | versões, manifesto, assinatura e publicação ([detalhes](docs/RELEASE.md)) |

Decisões, fluxos e motivos: [docs/architecture.md](docs/architecture.md).
