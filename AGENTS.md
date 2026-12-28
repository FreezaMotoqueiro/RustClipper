# Guia de manutenção

Leia, nesta ordem: este arquivo, `PROJECT_STATUS.md`, `ROADMAP.md`. Confira
`git status` antes de mudar algo.

## Regras

- Não diga que algo foi testado sem ter testado. Atualize `TEST_RESULTS.md` com
  sistema, versão e resultado.
- Nada de métricas simuladas nem botões sem função.
- Não copie código GPL. O projeto é MIT.
- Nenhuma dependência pode exigir root, administrador ou injeção em jogos.
- O original do usuário nunca é sobrescrito.
- Textos da interface ficam em `crates/rustclipper-core/locales/`, nos dois
  idiomas. Um teste acusa chaves faltando.
- `unsafe` só para chamadas de sistema, com comentário `SAFETY`.

## Conferir antes de enviar

```sh
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace --all-features
cargo build && scripts/e2e.sh && scripts/e2e-sources.sh
scripts/lint.sh && scripts/test-publish.sh && scripts/test-signing.sh
```

Conferir o Windows a partir do Linux: `packaging/windows/build.sh`, que baixa o
GStreamer oficial e gera o instalador.

Atalhos no KDE: `dbus-run-session -- scripts/e2e-plasma.py`, com o KWin 6 instalado.
Usa teclas reais em um KWin sem monitor e não toca na sua sessão.

`scripts/e2e-wayland.sh` precisa de sway, PipeWire, WirePlumber e
xdg-desktop-portal-wlr. Sem GPU, veja a variável `XDPW` no script.

## Onde mexer

| Quero mudar | Lugar |
|---|---|
| codificadores e a ordem de escolha | `rustclipper-media/src/encoders.rs` |
| fontes e caminhos de captura | `rustclipper-media/src/capture.rs` |
| atalhos globais, conflitos e prioridade | `rustclipper-platform/src/hotkeys/` |
| buffer do replay | `rustclipper-core/src/replay.rs` |
| estados da captura | `rustclipper-engine/src/state.rs` |
| mensagens entre processos | `rustclipper-engine/src/protocol.rs` |
| detecção de jogos | `rustclipper-platform/src/games.rs` |
| atualizações | `rustclipper-updater/`, com o fluxo em `docs/UPDATER.md` |
| publicação | `xtask/`, `.github/workflows/release.yml`, `scripts/publish-release.sh` |
| páginas e navegação | `rustclipper-ui/src/pages/`, `nav.rs` |
| cores, ícones e controles | `rustclipper-ui/src/theme/` |
| prévia e medidores | `rustclipper-media/src/{preview,meter}.rs`, `rustclipper-engine/src/monitor.rs` e `rustclipper-ui/src/components/` |

Depois de alterar dependências, rode
`scripts/licenses.py > docs/dependencias.md`. Depois de alterar o ícone em
`rustclipper-platform/src/icon.rs`, rode
`cargo run -p rustclipper-platform --example export_icons`.

## Armadilhas conhecidas

- O encerramento do pipeline não pode esperar em tarefas da própria thread de
  mensagens do GStreamer.
- Uma fonte de áudio que falha é retirada sem parar o vídeo. Erros atrasados de
  elementos já retirados devem ser ignorados.
- Mudou o atualizador, os pacotes ou o encerramento? Rode `scripts/test-versions.sh`
  e `scripts/e2e-update.sh`. O recurso `test-server` nunca vai para um pacote real.
- Não crie tags nem publique sem o dono do repositório pedir. Uma versão
  publicada não é alterada. A versão só muda por `cargo xtask`.
- No AppImage, `/proc/self/exe` aponta para uma montagem temporária. Para abrir o
  programa de novo use `rustclipper_core::process::launcher`.
- `RUSTCLIPPER_HOME` isola os testes. Nunca rode testes na pasta real.
