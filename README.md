# RustClipper

[![CI](https://github.com/FreezaMotoqueiro/RustClipper/actions/workflows/ci.yml/badge.svg?branch=main)](https://github.com/FreezaMotoqueiro/RustClipper/actions/workflows/ci.yml)
[![Versão](https://img.shields.io/github/v/release/FreezaMotoqueiro/RustClipper?label=vers%C3%A3o&sort=semver)](https://github.com/FreezaMotoqueiro/RustClipper/releases/latest)

Gravador de tela com replay instantâneo, escrito em Rust, para Windows e Linux.
Ele mantém os últimos segundos ou minutos da tela já codificados na memória e
salva esse trecho quando você pede, depois que o momento aconteceu.

> Versão 0.1.0, em desenvolvimento. O que já foi testado, e onde, está em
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
- **Codificação por hardware** (VA-API, AMF, NVENC, Quick Sync) escolhida por um
  teste real, com alternativa pela CPU.
- **Jogos** detectados (Steam, Proton, Wine e outros), com pastas e perfis
  próprios.
- **Galeria, player e editor** com corte, recorte de quadro, exportação e GIF.
- Capturas de tela, atalhos globais, bandeja, notificações, interface em
  português e inglês.

Não há telemetria nem conta. A única conexão é a consulta de versões novas no
GitHub, sem identificar você, e pode ser desligada.

## Downloads

**[Baixar a versão mais recente](https://github.com/FreezaMotoqueiro/RustClipper/releases/latest)**

> Ainda não há versão publicada nessa página. Até a primeira, a 0.2.0, use os
> artefatos de uma execução do
> [CI](https://github.com/FreezaMotoqueiro/RustClipper/actions/workflows/ci.yml?query=branch%3Amain)
> ou compile.

| Sistema | Arquivo |
|---|---|
| CachyOS e Arch | `rustclipper-…-x86_64.pkg.tar.zst` |
| Ubuntu 24.04, Debian 13 ou mais novos | `rustclipper_…_amd64.deb` |
| Fedora | `rustclipper-….x86_64.rpm` |
| Outros Linux com glibc 2.39 | `RustClipper-…-linux-x86_64.AppImage` |
| Windows 10 e 11 | `RustClipper-…-windows-x86_64-setup.exe` ou o `…-portable.zip` |

Depois de instalado, o RustClipper avisa quando há versão nova e atualiza por
**Configurações > Atualizações**. Só instala arquivos assinados pelo projeto, espera
a gravação terminar e volta à versão anterior se a nova não abrir
([como funciona](docs/UPDATER.md)).

Detalhes em [docs/instalacao.md](docs/instalacao.md) e uso em
[docs/manual.md](docs/manual.md).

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
- [Segurança](SECURITY.md)
- [Dependências e licenças](docs/dependencias.md)
- [Guia para quem for manter o projeto](AGENTS.md)

## Licença

MIT. As bibliotecas usadas têm as próprias licenças.
