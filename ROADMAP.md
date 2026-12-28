# Roadmap

Os estados estão explicados em [PROJECT_STATUS.md](PROJECT_STATUS.md).

| Fase | Situação | Falta |
|---|---|---|
| 1. Pesquisa e arquitetura | [PARCIAL] | observar o Adrenalin; análise nativa com REA |
| 2. Fundação | [CONCLUÍDO E TESTADO] | |
| 3. Captura funcional | [PARCIAL] | validar com GPU no KDE e no Windows |
| 4. Instant Replay | [CONCLUÍDO E TESTADO] em ambiente virtual | sessões longas |
| 5. Experiência desktop | [IMPLEMENTADO, VALIDAÇÃO PENDENTE] | bandeja e atalhos no Plasma e no Windows |
| 6. Captura avançada | [PARCIAL] | HDR, 10 bits |
| 7. Galeria | [IMPLEMENTADO, VALIDAÇÃO PENDENTE] | biblioteca com milhares de vídeos |
| 8. Editor | [PARCIAL] | corte inteligente, forma de onda |
| 9. Otimização | [PARCIAL] | medir com placa real e comparar com outros programas |
| 10. Distribuição e atualizações | [PARCIAL] | chave e primeira publicação; Flatpak; Authenticode |

## Próximos passos, por prioridade

1. Rodar no CachyOS com Radeon e Plasma Wayland: conferir se o caminho em
   Desempenho é o de GPU, medir CPU e testar os atalhos.
2. Rodar no Windows 11 com placa de vídeo e um jogo.
3. Sessões de 30 minutos, 1, 4 e 8 horas acompanhando memória e sincronia.
4. HDR e 10 bits.
5. Criar a chave de assinatura e publicar a 0.2.1 ([docs/RELEASE.md](docs/RELEASE.md));
   depois, Flatpak.
6. Corte inteligente e forma de onda no editor.
7. Overlay opcional, sem injetar código em jogos.
