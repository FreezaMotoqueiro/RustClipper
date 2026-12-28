# Problemas conhecidos

Restrições de projeto estão em [docs/limitations.md](docs/limitations.md).

- A interface nova só foi vista em X11 virtual, desenhada pela CPU. Plasma, Wayland e Windows
  dependem de teste em máquina real, assim como a prévia com texturas da placa.
- Os avisos por cima da tela, a captura de tela e a seleção de área só foram vistos em X11
  virtual e no sway. No Plasma, em jogos reais e em mais de um monitor físico, falta testar.
- O caminho com GPU (DMA-BUF e VA-API no Linux, D3D11 e AMF no Windows) nunca foi
  executado em uma placa. Se falhar, o programa deve cair para a CPU, o que
  aparece em Desempenho.
- `openh264enc` escreve `cmInitParaError` no terminal durante o teste de
  codificadores, embora o teste termine bem. É usado só se não houver opção
  melhor.
- Se o PipeWire estiver ativo sem gerenciador de sessão (WirePlumber), o início da
  captura no Wayland demora a desistir, de 30 a 90 segundos.
- A captura de uma janela no X11 depende de um gerenciador de janelas que publique
  a lista de janelas.
- Gravar três monitores em arquivos separados começou cerca de um segundo depois
  do comando na máquina de teste sem GPU.
- O instalador do Windows não tem assinatura digital, e o SmartScreen pode avisar.
- A 0.1.0 e a 0.2.0 saíram sem instaladores e sem chave pública, e não se atualizam
  sozinhas. É preciso instalar a 0.2.1 à mão.
- `chrono` está sem manutenção e a acessibilidade do egui usa um `zbus` com uma falha
  que pode desligá-la, sem afetar a captura. As duas exceções estão justificadas em
  `deny.toml`.
- O repositório usa SHA-256. Ferramentas de Git antigas e o `actions/checkout`
  podem falhar; o CI baixa o código por conta própria.
- Na 0.1.0, gravações convertidas para MP4 ou MOV perdiam parte do áudio. Corrigido na
  0.2.1; replays salvos não eram afetados.
- A interface precisa de OpenGL. Em Windows sem driver de vídeo, como algumas
  máquinas virtuais, a janela pode não abrir; a captura e a linha de comando
  funcionam.
