# Uso do REA

- **Ferramenta:** pacote npm `rea-agents` 7.2.0, licença MIT, código em
  `github.com/morluto/rea`.
- **O que foi feito:** o pacote foi baixado e inspecionado em pasta isolada; os
  comandos `--help` e `doctor` foram executados.
- **Resultado:** a ferramenta abre, mas `doctor` responde `healthy: false`, porque
  nenhum dos analisadores que ela aciona (Ghidra, IDA, JADX, Kuna, Hopper) estava
  configurado.
- **Alvo:** não havia instalação do AMD Adrenalin.

Portanto **nenhuma análise de binário foi realizada**, e nenhuma afirmação deste
projeto se apoia em engenharia reversa. A pesquisa usou código público e
documentação oficial.

**Pendente:** em um Windows com Radeon, instalar um analisador compatível, repetir
`doctor` e observar os fluxos do Adrenalin listados em
[adrenalin-analysis.md](adrenalin-analysis.md).
