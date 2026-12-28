# RustClipper

[![CI](https://github.com/FreezaMotoqueiro/RustClipper/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/FreezaMotoqueiro/RustClipper/actions/workflows/ci.yml)
[![Versão](https://img.shields.io/github/v/release/FreezaMotoqueiro/RustClipper?label=vers%C3%A3o&sort=semver)](https://github.com/FreezaMotoqueiro/RustClipper/releases/latest)

Gravador de tela com replay instantâneo, escrito em Rust, para Windows e Linux.
Ele mantém os últimos segundos ou minutos da tela já codificados na memória e
salva esse trecho quando você pede, depois que o momento aconteceu.

![Tela de gravação, com a prévia, o replay ligado e os clipes recentes](docs/imagens/tela-gravar.png)

> Em desenvolvimento. O que já foi testado, e onde, está em
> [TEST_RESULTS.md](TEST_RESULTS.md). O que falta está em
> [PROJECT_STATUS.md](PROJECT_STATUS.md).

## O que faz

- **Replay instantâneo** de 15 segundos a 15 minutos, em RAM, disco ou híbrido.
- **Gravação** com pausa, ao mesmo tempo que o replay, e recuperação de
  arquivos interrompidos.
- **Captura** de um monitor, vários monitores separados ou combinados em um
  vídeo, janela e região.
- **Áudio** do sistema, microfone e aplicativos, com faixas separadas, filtros
  e apertar para falar.
- **Mixer** com medidores do sinal real, ganho de −60 a +12 dB e silêncio por canal, sem
  interromper a gravação.
- **Prévia** do que está sendo capturado, com detalhe ajustável ou desligada.
- **Codificação por hardware** (VA-API, AMF, NVENC, Quick Sync) escolhida por um
  teste real, com alternativa pela CPU.
- **Jogos** detectados (Steam, Proton, Wine e outros), com pastas e perfis
  próprios.
- **Galeria, player e editor** com corte, recorte de quadro, exportação e GIF.
- **Capturas de tela** inteiras, por monitor ou de uma área, com ou sem replay.
- **Avisos por cima da tela** que não tiram o foco do jogo.
- Atalhos globais, bandeja, interface em português e inglês.

Não há telemetria nem conta. A única conexão é a consulta de versões novas no
GitHub, sem identificar você, e pode ser desligada.

## Downloads

<!-- downloads: gerado por `cargo xtask set-version` -->
[![Baixar para Windows](docs/imagens/baixar-windows.svg)](https://github.com/FreezaMotoqueiro/RustClipper/releases/latest/download/RustClipper-Setup.exe)
[![Baixar para Linux](docs/imagens/baixar-linux.svg)](https://github.com/FreezaMotoqueiro/RustClipper/releases/latest/download/RustClipper-x86_64.AppImage)
[![Baixar para CachyOS e Arch Linux](docs/imagens/baixar-arch.svg)](https://github.com/FreezaMotoqueiro/RustClipper/releases/latest/download/rustclipper-x86_64.pkg.tar.zst)

Outras opções: [Ubuntu e Debian](https://github.com/FreezaMotoqueiro/RustClipper/releases/latest/download/rustclipper_amd64.deb), [Fedora](https://github.com/FreezaMotoqueiro/RustClipper/releases/latest/download/rustclipper-x86_64.rpm), [Windows portátil](https://github.com/FreezaMotoqueiro/RustClipper/releases/latest/download/RustClipper-Windows-Portable.zip) e
[todas as versões](https://github.com/FreezaMotoqueiro/RustClipper/releases).
<!-- fim dos downloads -->

| Seu sistema | O que baixar | Como instalar |
|---|---|---|
| Windows 10 e 11 | Instalador | Abra o arquivo e clique em Instalar |
| CachyOS e Arch | Pacote `.pkg.tar.zst` | Abra com o instalador de pacotes, ou `sudo pacman -U ./arquivo` |
| Ubuntu 24.04, Debian 13 ou mais novos | Pacote `.deb` | Abra com a central de programas, ou `sudo apt install ./arquivo` |
| Fedora | Pacote `.rpm` | Abra com a central de programas, ou `sudo dnf install ./arquivo` |
| Outros Linux com glibc 2.39 | AppImage | Marque como executável e abra |

Passo a passo com solução de problemas no [guia do usuário](docs/GUIA-DO-USUARIO.md).

Depois de instalado, o RustClipper avisa quando há versão nova e atualiza por
**Configurações > Atualizações**. Só instala arquivos assinados pelo projeto, espera
a gravação terminar e volta à versão anterior se a nova não abrir
([como funciona](docs/UPDATER.md)).

Detalhes em [docs/instalacao.md](docs/instalacao.md) e uso em
[docs/manual.md](docs/manual.md). Para compilar a versão em desenvolvimento, veja abaixo.

## Compilar

```sh
scripts/ubuntu-deps.sh          # ou as dependências do PKGBUILD
cargo run -p rustclipper-app    # abre a interface
cargo test --workspace --all-features
```

Rust 1.92 ou mais novo e GStreamer 1.22 ou mais novo. Pacotes:
`packaging/linux/build.sh` e `packaging/windows/build.sh`.

## Documentação

- [Arquitetura](ARCHITECTURE.md) e [detalhes](docs/architecture.md)
- [Desempenho](docs/performance.md), [limitações](docs/limitations.md) e
  [problemas conhecidos](KNOWN_ISSUES.md)
- [Pesquisa sobre OBS, Adrenalin, captura no Linux e REA](docs/research/)
- [Atualizador](docs/UPDATER.md), [recuperação](docs/RECOVERY.md) e
  [pacotes](docs/PACKAGING.md)
- [Publicar uma versão](docs/RELEASE.md) e [assinaturas](docs/SIGNING.md)
- [Guia do usuário](docs/GUIA-DO-USUARIO.md)
- [Segurança](SECURITY.md)
- [Dependências e licenças](docs/dependencias.md)
- [Guia para quem for manter o projeto](AGENTS.md)

## Licença

MIT. As bibliotecas usadas têm as próprias licenças.
