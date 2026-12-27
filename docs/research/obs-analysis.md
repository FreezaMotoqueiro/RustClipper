# Análise do OBS Studio

- **Aplicativo:** OBS Studio 30.2.3, código do pacote-fonte do Ubuntu.
- **Método:** leitura do código. O programa não foi executado.
- **Licença:** GPL-2.0 ou posterior. Nenhum trecho foi copiado; o RustClipper é
  uma implementação independente sob MIT.
- **Fora da análise:** o pacote do Ubuntu não traz `win-capture`, então a captura
  do OBS no Windows não foi estudada.

| Funcionalidade | Comportamento | Evidência | Onde | No RustClipper | Desempenho e compatibilidade |
|---|---|---|---|---|---|
| Replay guarda pacotes codificados | fila de pacotes com contagem de referências | Confirmada por código-fonte | `plugins/obs-ffmpeg/obs-ffmpeg-mux.c` | mesma ideia, por grupos de imagens compartilhados | custo próximo ao de gravar; Windows e Linux |
| Descarte | por tempo e tamanho, só com mais de 2 quadros-chave, avançando até o próximo | Confirmada por código-fonte | `replay_buffer_purge` | descarta grupos inteiros | constante |
| Limites padrão | 15 s e 500 MB | Confirmada por código-fonte | mesmo arquivo | 60 s e 512 MB em RAM, com excedente no disco | configurável |
| Momento do salvamento | registra o tempo do comando e espera o pacote correspondente | Confirmada por código-fonte | `save_ts` | corta pelo tempo do comando | evita perder o fim |
| Escrita | em outra thread, uma por vez | Confirmada por código-fonte | `replay_buffer_save`, `muxing` | em outra thread, várias ao mesmo tempo | salvamentos seguidos não são recusados |
| Quadros perdidos | contados pelos intervalos do relógio de vídeo | Confirmada por código-fonte | `libobs/obs-video.c` | contados por intervalos sem quadro | métrica real na página Desempenho |
| Captura no Wayland | portal e PipeWire, negociando modificadores DMA-BUF e retirando os que falham | Confirmada por código-fonte | `plugins/linux-pipewire` | portal e `pipewiresrc`; caminhos alternativos testados em sequência | evita copiar pela CPU |
| Captura no X11 | tela por XSHM e janela por XComposite | Confirmada por código-fonte | `plugins/linux-capture` | `ximagesrc` com XSHM | janela coberta pode não ser capturada igual ao OBS |
| Sobrecarga menor que a do OBS | não medida | Hipótese pendente de validação | | comparar no mesmo hardware | |
