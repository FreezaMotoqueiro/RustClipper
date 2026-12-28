# Arquitetura em detalhe

## Decisões

Todas são decisões arquiteturais do RustClipper. A pesquisa que as apoia está em
[research](research/).

| Decisão | Motivo | Custo aceito |
|---|---|---|
| GStreamer para capturar e codificar | uma só base para PipeWire, X11, Direct3D 11, VA-API, AMF, NVENC e Quick Sync; LGPL | mais dependências; no Windows as DLLs acompanham o programa |
| Buffer, multiplexação e recuperação próprios | replay e gravação precisam compartilhar pacotes, e o corte precisa ser exato | mais código para testar |
| Dois processos | a janela pode fechar ou falhar sem perder a gravação; menos memória em segundo plano | protocolo local para manter |
| egui com OpenGL | leve, sem navegador embutido, desenha só quando algo muda | componentes visuais feitos à mão |
| Testar cada codificador codificando de verdade, em um processo separado | um codificador pode existir e falhar, travar ou derrubar o processo; isso aconteceu no Windows do CI | cerca de um segundo ao iniciar |
| Sem x264/x265 no pacote do Windows | são GPL | sem placa compatível, usa Media Foundation ou OpenH264 |

## Tempo

Vídeo e áudio usam o relógio monotônico do pipeline. Os pacotes carregam esse
tempo até o arquivo, então salvar e gravar não reestimam a sincronia. Uma
interrupção da captura abre uma nova *época*: trechos de épocas diferentes nunca
são colados como se fossem contínuos.

## Buffer do replay

- A unidade é o grupo de imagens (GOP), que começa em um quadro-chave. O padrão é
  um por segundo.
- Os grupos são imutáveis e compartilhados por referência. Salvar tira uma
  *fotografia* da lista sem copiar vídeo nem parar a captura, e vários
  salvamentos podem ocorrer ao mesmo tempo.
- O descarte é por tempo e por limite de memória ou disco.
- **RAM** guarda tudo na memória. **Disco** escreve cada grupo em arquivo.
  **Híbrido** mantém os recentes na memória e passa os antigos para o disco
  quando o limite é atingido.
- **Salvamento rápido** começa no quadro-chave anterior ao ponto pedido, por isso
  pode incluir até cerca de um segundo a mais. **Preciso** recodifica para
  começar no quadro certo.

## Gravação e recuperação

A gravação vai para `.rcpart.mkv`, legível mesmo se o processo morrer, e tem um
registro ao lado. Ao parar, o arquivo é remontado no contêiner escolhido, aberto
para conferência e só então recebe o nome final. Na próxima inicialização, os
registros sem conclusão aparecem como gravações interrompidas, para recuperar ou
descartar.

## Captura

| Sistema | Fonte | Caminho preferido |
|---|---|---|
| Linux, Wayland | portal ScreenCast e PipeWire | DMA-BUF e VA-API na GPU |
| Linux, X11 | `ximagesrc` | memória comum, conversão na GPU quando possível |
| Windows | `d3d11screencapturesrc` (DXGI ou WGC) | textura D3D11 até o codificador |

Cada caminho é tentado na ordem e só é aceito quando entrega quadros. O último
sempre converte pela CPU. O caminho em uso aparece em Desempenho e no registro.

### Captura de tela

O motor tenta, em ordem: o próximo quadro da captura em andamento, na resolução da fonte e antes da
escala do vídeo; uma leitura única da fonte (X11 e Windows); no Wayland, a sessão já autorizada,
o portal de imagem e o portal de vídeo com a permissão guardada. Uma recusa do usuário encerra a
tentativa. A gravação nunca é reiniciada. Uma thread obtém a imagem e outra grava o arquivo.

A seleção de área é outro processo (`rustclipper select-region`), que recebe a imagem congelada pela
entrada padrão e devolve coordenadas. Quem recorta é o motor, a partir da imagem original.

### Avisos

`engine/src/notice.rs` decide por onde cada aviso sai: só no histórico, por cima da tela ou pelo
sistema, nunca por dois caminhos externos. `platform/src/overlay` desenha por software em uma
superfície `wlr-layer-shell` (Wayland), uma janela sem foco e sem entrada (X11) ou uma janela em
camadas com `WDA_EXCLUDEFROMCAPTURE` (Windows). Parada, a thread dorme sem temporizador. A fila
mostra 3, guarda 6 e agrupa repetidos. Antes de uma captura de tela o aviso é retirado, e os
quadros que ainda poderiam mostrá-lo são descartados.

## Interface e processo de captura

Mensagens JSON com tamanho prefixado e, quando preciso, um bloco binário (prévia
e imagens). O estado é publicado quando muda. O soquete fica em pasta do usuário e não há porta de rede.

### Prévia

- Durante uma captura, copia **referências** dos quadros que entram no codificador, reduz
  na mesma memória em que eles estão (GPU quando possível) e guarda só o mais recente. Fila
  cheia descarta a imagem da prévia, nunca a da gravação.
- Se isso falhar, decodifica os pacotes já prontos.
- Sem captura, abre a fonte escolhida em baixa taxa, sem codificar. No Wayland, só depois de
  a pessoa escolher a tela pelo sistema.
- Sem pedidos da interface por 1,2 s, tudo é fechado. Janela minimizada não pede nada.

### Atraso do codificador

O tempo entre a captura de um quadro e a chegada ao codificador é medido em relação ao menor
já visto. Acima de dois quadros, a prévia cai para dois por segundo durante dois segundos.
Acima de meio segundo, o quadro é descartado antes da conversão, para o atraso não crescer.

### Mixer

Cada canal (`system`, `mic`, `app:Nome`) tem ganho e medidor no próprio pipeline de áudio.
O medidor lê as amostras depois do ganho e soma pico, RMS e estouro desde a última leitura.
O ganho muda com uma rampa curta, sem estalos e sem reiniciar a captura. Um jogo com ganho
próprio tem o do perfil alterado, porque é o que está valendo.

`RUSTCLIPPER_HOME` isola uma instância inteira em uma pasta, o que os testes usam.

## Dados

- Campos novos têm valor padrão, então arquivos antigos são lidos sem conversão. A chave
  antiga que desligava o som do sistema aparece no mixer como canal silenciado.
- Configurações em TOML, com versão de esquema, gravação atômica e cópia de
  segurança quando o arquivo está corrompido.
- Biblioteca em SQLite. Os vídeos continuam sendo arquivos comuns nas pastas do
  usuário, e a biblioteca pode ser reconstruída a partir deles.
