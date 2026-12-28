# Recuperar uma instalação

Vídeos, configurações e biblioteca ficam fora da pasta do programa. Nada abaixo os
apaga.

## A atualização falhou e o programa abre

Nada a fazer. A página **Configurações > Atualizações** explica o que houve. Se a
versão nova não funcionou, a anterior foi restaurada.

## O programa não abre depois de atualizar

Baixe a versão que funcionava em
[Releases](https://github.com/FreezaMotoqueiro/RustClipper/releases) e instale por
cima, trocando `1.2.0` pelo número:

| Instalação | Como voltar |
|---|---|
| Instalador do Windows | execute o `-setup.exe` antigo |
| Portátil do Windows | extraia o zip antigo em outra pasta |
| AppImage | use o arquivo antigo |
| Arch | `sudo pacman -U rustclipper-1.2.0-1-x86_64.pkg.tar.zst` |
| Debian e Ubuntu | `sudo apt install --allow-downgrades ./rustclipper_1.2.0_amd64.deb` |
| Fedora | `sudo dnf downgrade ./rustclipper-1.2.0-1.x86_64.rpm` |

Depois, use **Ignorar esta versão** para ela não ser oferecida de novo.

## A máquina desligou durante a atualização

Abra o programa. Se ele não abrir, instale por cima como acima. No portátil do
Windows, os arquivos antigos podem estar em `.rustclipper-update\old`, dentro da
pasta do programa.

## Recuperar configurações e biblioteca

Antes de cada atualização elas são copiadas para `update/backup/`, na pasta de
estado:

- Linux: `~/.local/state/rustclipper/update/backup/`
- Windows: `%LOCALAPPDATA%\RustClipper\state\update\backup\`

Com o programa fechado, copie os arquivos de volta para o lugar.

## Recomeçar o atualizador

Feche o programa e apague a pasta `update` do caminho acima. A próxima consulta
parte do zero.

## Pedir ajuda

Inclua `atualizacao.log` e `captura.log`, da pasta `logs` ao lado de `update`, e a
versão mostrada em **Sobre**. Confira antes se há nomes de pastas que você não quer
mostrar.
