# Desempenho

## Ambiente medido

Máquina virtual com 4 núcleos de um Xeon a 2,60 GHz, **sem GPU**, Ubuntu 24.04,
GStreamer 1.24.2, X11 virtual (Xvfb), versão de lançamento 0.1.0 em 27/12/2026.
A cena era um vídeo de teste em movimento, a 1920x1080 e 60 fps, com H.264 pelo
x264, replay de 15 s e áudio desligado. O procedimento é `scripts/measure.sh`.

Este é o pior caminho possível: conversão e codificação pela CPU, em uma máquina
que também gerava a imagem. **Não representa uma placa Radeon.**

| Estado | CPU (100% = um núcleo) | RSS | PSS | Memória privada |
|---|---|---|---|---|
| Parado, sem janela, replay desligado | 0,13% | 48 MiB | 43 MiB | 41 MiB |
| Replay ativo, 1ª janela de 12 s | 167% | 355 MiB | 338 MiB | 324 MiB |
| Replay ativo, 2ª janela de 12 s | 164% | 356 MiB | 338 MiB | 324 MiB |
| Replay ativo por 7 min, 1ª metade | 193% | 353 MiB | 336 MiB | 322 MiB |
| Replay ativo por 7 min, 2ª metade | 181% | 355 MiB | 338 MiB | 323 MiB |

O programa informou 60 fps e nenhum quadro perdido nas duas execuções. Na de 7 minutos
outras tarefas também usaram a máquina. Os valores
de memória incluem o replay guardado e os quadros em uso pelo codificador.

## Comparação com as metas

| Meta | Situação |
|---|---|
| Parado abaixo de 0,5% de CPU | atingida no ambiente medido |
| Parado abaixo de 100 MiB privados | atingida no ambiente medido (41 MiB) |
| Replay 1080p60 por hardware abaixo de 3% de CPU | **pendente**: não havia GPU |
| Impacto abaixo de 5% nos jogos | **pendente** |
| Memória estável | estável por 7 minutos (1 MiB de diferença, descritores constantes); sessões de 30 minutos a 24 horas **pendentes** |
| Quadros perdidos abaixo de 0,1% | nenhum em 7 minutos; sessão longa **pendente** |

Não foram medidos: GPU 3D, uso do codificador da placa, memória de vídeo, escrita
em disco, nem comparação com OBS, Adrenalin ou GPU Screen Recorder.

## O que mantém o custo baixo

- Um codificador por saída, compartilhado pelo replay e pela gravação.
- Salvar um replay copia pacotes prontos.
- A imagem fica na GPU quando o driver permite.
- A prévia só é decodificada enquanto está visível.
- A janela redesenha quando algo muda.
- A memória liberada pelos testes de codificador volta ao sistema.

## Medir na sua máquina

`scripts/measure.sh` usa uma tela virtual. Para o uso real, abra **Desempenho** com
o replay ligado e compare a CPU com `top -p $(pgrep -f 'rustclipper daemon')`.
