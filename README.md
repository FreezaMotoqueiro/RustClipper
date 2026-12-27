# RustClipper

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

Não há telemetria nem conta. Nada sai do computador.

## Instalar

| Sistema | Como |
|---|---|
| CachyOS e Arch | `cd packaging/arch && makepkg -si` |
| Ubuntu 24.04, Debian 13 | `sudo apt install ./rustclipper_0.1.0_amd64.deb` |
| Windows 10 e 11 | `RustClipper-Setup-x86_64.exe` ou o zip portátil |

Os pacotes ficam nos artefatos de cada execução do CI. Detalhes em
[docs/instalacao.md](docs/instalacao.md) e uso em [docs/manual.md](docs/manual.md).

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
- [Dependências e licenças](docs/dependencias.md)
- [Guia para quem for manter o projeto](AGENTS.md)

## Licença

MIT. As bibliotecas usadas têm as próprias licenças.
