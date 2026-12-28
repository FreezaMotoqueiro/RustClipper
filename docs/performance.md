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

## Interface nova comparada com a 0.2.1

Medido em 28/12/2026, em outra máquina virtual: 4 núcleos de um Xeon a 2,10 GHz, sem GPU,
X11 virtual, mesmos comandos nas duas versões. 100% = um núcleo.

| Processo de captura (`scripts/measure.sh`) | 0.2.1 | Interface nova |
|---|---|---|
| Parado | 0,13%, 13 MiB privados | 0,13%, 17 MiB |
| Replay 1080p60, 1ª metade | 113,4%, 300 MiB | 113,7%, 304 MiB |
| Replay 1080p60, 2ª metade | 114,3%, 304 MiB | 113,8%, 304 MiB |

| Janela de 1240x780, em 12 s | 0.2.1 | Interface nova |
|---|---|---|
| Galeria, parado | 2%, 157 MiB | 1%, 148 MiB |
| Galeria, com replay | 21%, 155 MiB | 19%, 147 MiB |
| Captura (antiga) e Gravar (nova), parado | 1%, 52 MiB | 178%, 136 MiB |
| Captura (antiga) e Gravar (nova), com replay | 19%, 52 MiB | 132%, 135 MiB |
| Gravar, prévia Econômica e desligada, parado | não havia | 106% e 2% |
| Gravar, minimizada | não medido | 0% |

A diferença em Gravar é a prévia a 30 quadros por segundo, que antes não existia sem captura.
Nesta máquina a CPU também faz o papel da placa de vídeo: cerca de quatro quintos do tempo
foram gastos no desenho por software (`llvmpipe`). Com placa, o custo real **falta medir**.
Parado, o processo de captura usa 11% para ler a tela para a prévia, e volta a zero ao sair da
página.

Com quatro processos ocupando todos os núcleos e a página Gravar aberta, 25 s de replay e 6 s de gravação
perderam 32 quadros na 0.2.1 e de 37 a 130 na versão nova, em duas execuções.

## Avisos e capturas de tela

Medido em 28/12/2026 com `scripts/measure.sh` e variações dele, em 4 núcleos de um Xeon a 2,30 GHz,
sem GPU, X11 virtual em 1920x1080.

| Estado | CPU (100% = um núcleo) | Memória privada |
|---|---|---|
| Parado, avisos ligados, nenhum mostrado | 0,12% | 16 MiB |
| Parado depois de 3 imagens e 3 avisos | 0,10% | 63 MiB |
| Depois de 23, 43 e 63 imagens seguidas | até 1% | 99, 52 e 55 MiB |
| Replay 1080p60, sem avisos | 98% a 103% | 306 a 309 MiB |
| Replay 1080p60 durante 4 imagens e seus avisos | 120% | 358 MiB |

Uma imagem durante a captura não custou quadros à gravação. O que sobra na memória depois da
primeira imagem são bibliotecas carregadas e buffers; ela não cresce com o uso.

## O que mantém o custo baixo

- Um codificador por saída, compartilhado pelo replay e pela gravação.
- Salvar um replay copia pacotes prontos.
- A imagem fica na GPU quando o driver permite.
- A prévia só existe enquanto está visível, reaproveita os quadros da captura e cede a vez
  quando o codificador está no limite.
- A janela redesenha quando algo muda.
- A memória liberada pelos testes de codificador volta ao sistema.

## Medir na sua máquina

`scripts/measure.sh` usa uma tela virtual. Para o uso real, abra **Desempenho** com
o replay ligado e compare a CPU com `top -p $(pgrep -f 'rustclipper daemon')`.
