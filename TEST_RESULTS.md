# Resultados dos testes

Data: 27/12/2026. Versão 0.1.0. Nada abaixo foi executado em uma placa de vídeo
nem em um computador físico.

## Ambientes

| Nome | Descrição |
|---|---|
| Local | máquina virtual, 4 núcleos, sem GPU, Ubuntu 24.04, GStreamer 1.24.2 |
| CI Ubuntu, CI Arch | executores do GitHub |
| CI Windows | executor `windows-latest` do GitHub, GStreamer 1.28.10 incluído no pacote |

## Automatizados

| Teste | Local |
|---|---|
| Formatação e clippy sem avisos | passou |
| Unidade: core 24, plataforma 10, biblioteca 5, motor 4, mídia 4, interface 3, aplicativo 1 | 51 de 51 |
| Mídia com fonte sintética: replay e gravação no mesmo codificador, divisão de arquivo, edição e exportação, recuperação, codecs por software, quadros B e sincronia | 6 de 6 |

## Ponta a ponta no Linux

Os vídeos são conferidos com `ffprobe` e decodificação completa pelo FFmpeg, ou pela
cor de pontos conhecidos.

| Script | O que confere | Resultado local |
|---|---|---|
| `scripts/e2e.sh` | assistente obrigatório, instância única, replay com histórico parcial, gravação com replay e atalho global, pausa, imagem, queda e volta do áudio, `kill -9` e recuperação, encerramento com gravação ativa | passou |
| `scripts/e2e-sources.sh` | monitor, três monitores separados, dois combinados com posição trocada, região, janela, monitor ausente não é trocado por outro | passou |
| `scripts/e2e-wayland.sh` | portal, PipeWire, replay e gravação no sway | passou, com uma cópia do xdg-desktop-portal-wlr sem a exigência de GPU |

A interface foi conferida visualmente em X11 virtual: assistente, todas as páginas,
galeria, player, editor, prévia de GIF e exportação precisa com recorte, cujo
arquivo foi decodificado.

## Integração contínua

Execução do commit `93aa4d8`:

| Tarefa | O que faz | Resultado |
|---|---|---|
| Ubuntu 24.04 | formatação, clippy, todos os testes, `e2e.sh`, `e2e-sources.sh`, gera os pacotes e instala o `.deb` | passou |
| Arch Linux | `makepkg`, instala o pacote e abre a linha de comando | passou |
| Windows | instala em silêncio, testa codificadores, grava 5 s da tela com Direct3D 11 e Media Foundation, encerra e desinstala | passou |

O vídeo do Windows foi conferido pelo próprio programa ao salvar (o arquivo é
reaberto e validado) e pelo tamanho, não por outro decodificador. Esse Windows não
tem placa de vídeo nem dispositivo de som, e a interface gráfica não foi aberta
nele.

O teste no Windows encontrou uma falha real: o SVT-AV1 novo recusava a
configuração usada e derrubava o processo de captura ao iniciar. A configuração
foi corrigida e os testes de codificador passaram para um processo separado.

Uma execução no Ubuntu falhou uma vez em
`replay_and_recording_share_one_encoder`: o MP4 saiu 0,25 s mais longo que o MKV de
origem, acima da tolerância de 0,1 s. Não se repetiu em 10 execuções locais, nove
delas com três cópias em paralelo. A causa não foi encontrada; o teste agora mostra
a duração de cada trilha se acontecer de novo.

## Medições

[docs/performance.md](docs/performance.md).

## Cenários da especificação ainda não executados

- Replay de 5 e 15 minutos em tempo real e dez salvamentos seguidos na interface.
- Monitores físicos, com resoluções diferentes, e desconexão durante gravação.
- 1440p60, 2160p60, 120 fps e HDR.
- Troca de dispositivo de áudio, microfone removido.
- Disco cheio ou removido.
- Suspensão, reinício do computador e sessões de 30 minutos ou mais.
- Biblioteca com milhares de vídeos.
- Jogos nativos, Proton e Wine; mudança de resolução em jogo.
- Permissão revogada no Wayland.
- Mais de uma GPU.
- Comparações com outros gravadores.
