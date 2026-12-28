# Publicar uma versão

Um botão no GitHub ou um comando prepara a versão. A tag faz o resto: o GitHub testa,
compila, assina, confere e publica.

```sh
cargo xtask release minor --publish
```

Os comandos deste guia são iguais no PowerShell e no Bash, exceto onde há dois
blocos.

## Antes da primeira publicação

Só uma vez, na página do repositório no GitHub:

1. Crie a chave de assinatura e cadastre os secrets: [SIGNING.md](SIGNING.md).
2. Em **Settings > Environments**, crie `release`. Ponha a si mesmo em *Required
   reviewers* e limite *Deployment branches and tags* às tags `v*` e à branch
   `main`. Cada publicação pede a aprovação duas vezes: para conferir a chave
   antes de compilar e para publicar.
3. Em **Settings > Rules > Rulesets**, proteja as tags `v*` contra alteração e
   exclusão e a `main` contra force push. O comando com `--publish` envia direto
   para a `main`; se ela exigir pull request, use o caminho sem `--publish`.
4. Em **Settings > Actions > General**, deixe *Workflow permissions* em *Read
   repository contents*. Só a etapa de publicação pede escrita.
5. Opcional: **Settings > General > Releases > Enable release immutability**
   impede trocar arquivos depois da publicação. O processo daqui é compatível,
   porque só publica depois de enviar e conferir tudo.

## Números de versão

A versão vem de um lugar só: `version` em `[workspace.package]` no `Cargo.toml`.
O comando atualiza as cópias que outros formatos exigem, e o CI recusa
diferenças (`cargo xtask check-versions`).

| Mudança | Comando | De 1.2.3 para |
|---|---|---|
| correção | `cargo xtask release patch` | 1.2.4 |
| novidade compatível | `cargo xtask release minor` | 1.3.0 |
| mudança que quebra algo | `cargo xtask release major` | 2.0.0 |
| versão de testes | `cargo xtask release --version 1.3.0-beta.1` | 1.3.0-beta.1 |
| candidata a final | `cargo xtask release --version 1.3.0-rc.1` | 1.3.0-rc.1 |

`beta` e `rc` saem como *pre-release* e só são oferecidas a quem escolheu o canal
Beta. As versões finais são o canal Estável.

A tag `0.1.0`, criada à mão e sem o `v`, não inicia nada e pode continuar ali. O
atualizador existe a partir da 0.2.0, que precisa ser instalada à mão por quem
tiver a 0.1.0.

## Publicar pelo site

Depois de descrever as mudanças em `## Não lançado`, no `CHANGELOG.md` da `main`,
abra **Actions > Nova versão > Run workflow**, escolha `patch`, `minor` ou `major` e
confirme. O commit, a tag e a publicação saem daí. Se a `main` ou as tags `v*`
tiverem regras de proteção, libere o *GitHub Actions* nelas ou use o terminal.

## Publicar pelo terminal

1. Descreva as mudanças em `## Não lançado`, no `CHANGELOG.md`. Esse texto vira as
   notas da versão. Escreva só o que mudou de fato.
2. Com tudo na `main` e o CI verde, veja o que aconteceria:

   ```sh
   cargo xtask release minor --dry-run
   ```
3. Publique:

   ```sh
   cargo xtask release minor --publish
   ```

   O comando confere o repositório, muda a versão, roda formatação, clippy e
   testes, mostra as mudanças e pergunta antes de criar o commit e a tag. Commit e
   tag são enviados juntos. Se algo falhar ou você responder não, os arquivos
   voltam ao que eram.

   Sem `--publish`, ele cria o commit e a tag só no seu computador e mostra os
   comandos para enviar ou desfazer.
4. Aprove as etapas e acompanhe em
   [Actions > Publicação](https://github.com/FreezaMotoqueiro/RustClipper/actions/workflows/release.yml).

## O que o GitHub faz

1. Confere a tag: formato, igual ao `Cargo.toml`, commit da `main`, seção no
   histórico e versão ainda não publicada.
2. Confere se a chave dos secrets corresponde à chave pública do código.
3. Roda o [mesmo CI](../.github/workflows/ci.yml) dos pull requests, sem cache:
   testes, pacotes, instalação e atualização de teste em cada sistema.
4. Gera `update-manifest.json` e `SHA256SUMS` a partir dos pacotes e assina os dois.
5. Cria um rascunho, envia os arquivos, **baixa tudo de novo** e confere nomes,
   tamanhos, resumos e assinaturas.
6. Só então publica.

Um commit comum nunca publica nada.

## Conferir uma versão publicada

A página deve ter 11 arquivos: sete pacotes, `update-manifest.json`, `SHA256SUMS`
e as duas assinaturas. Para conferir à mão, no código da mesma versão, com os
arquivos em `baixados`:

```sh
git checkout v1.3.0
cargo xtask verify --dir baixados
```

Conferir um arquivo sem o código, no Bash:

```sh
sha256sum -c --ignore-missing SHA256SUMS
```

No PowerShell:

```powershell
$f = 'RustClipper-1.3.0-windows-x86_64-setup.exe'
(Get-FileHash $f).Hash.ToLower() -eq ((Select-String $f SHA256SUMS).Line -split ' ')[0]
```

## Quando algo dá errado

| Situação | O que fazer |
|---|---|
| Falhou antes do rascunho | Em Actions, **Re-run failed jobs**. Se a falha está no código, veja abaixo |
| Falhou com o rascunho incompleto | **Re-run failed jobs**, ou rode **Publicação** à mão com a tag. O rascunho do mesmo commit é reaproveitado |
| "o rascunho é de outro commit" | Apague o rascunho em Releases e rode de novo |
| Falha no código, versão não publicada | Corrija e publique o número seguinte. Não mova a tag |
| Versão publicada com defeito | Veja abaixo. Nunca troque os arquivos |
| Chave comprometida | [SIGNING.md](SIGNING.md) |

**Versão publicada com defeito.** Publique logo uma correção com `release patch`.
Enquanto ela não sai, edite a versão no GitHub e marque *Set as a pre-release*:
quem está no canal Estável deixa de recebê-la. Quem já instalou não volta sozinho,
porque o atualizador nunca instala uma versão menor. Oriente com
[RECOVERY.md](RECOVERY.md).

## Testar a atualização antes de publicar

`scripts/test-versions.sh` compila duas versões de teste, assinadas com uma chave
descartável, e `scripts/e2e-update.sh` atualiza de uma para a outra com um
servidor local:

```sh
scripts/test-versions.sh /tmp/versoes appimage
scripts/e2e-update.sh /tmp/versoes appimage
```

O CI faz isso para AppImage, Arch, Debian, Ubuntu, Fedora e, com
`scripts/e2e-update-windows.ps1`, para o instalador e o portátil do Windows. Os
executáveis publicados não aceitam o servidor nem a chave de teste, e os scripts
de empacotamento recusam um que aceite.
