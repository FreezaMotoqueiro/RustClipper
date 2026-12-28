# Assinaturas

O RustClipper só instala uma atualização assinada pela chave do projeto. A
assinatura cobre `update-manifest.json`, que traz o tamanho e o SHA-256 de cada
pacote. Não existe opção para pular a verificação.

O formato é o do [minisign](https://jedisct1.github.io/minisign/) (Ed25519), pelas
bibliotecas `minisign` e `minisign-verify`. Nada de criptografia foi escrito aqui.

- **Chave pública**: `crates/rustclipper-updater/keys/release.pub`, embutida no
  programa. Pode ter mais de uma, uma por linha.
- **Chave privada**: fica só com o mantenedor e nos secrets do GitHub.

Enquanto `release.pub` não tiver nenhuma chave, o atualizador recusa tudo e o
comando de publicação não prossegue.

## Criar a chave

No seu computador, fora de qualquer pasta sincronizada:

```sh
cargo xtask keys generate --output ~/chaves/rustclipper.key
```

```powershell
cargo xtask keys generate --output $HOME\chaves\rustclipper.key
```

O comando pede uma senha, grava a chave privada e acrescenta a pública a
`release.pub`. Faça o commit de `release.pub`.

**Nunca** envie a chave privada ou a senha por mensagem, chat ou e-mail, nem as
coloque no repositório.

## Cadastrar os secrets

Em **Settings > Environments > release > Environment secrets**:

| Nome | Conteúdo |
|---|---|
| `RUSTCLIPPER_UPDATE_SIGNING_KEY` | o conteúdo inteiro do arquivo da chave privada |
| `RUSTCLIPPER_UPDATE_SIGNING_PASSWORD` | a senha escolhida |

Use os do *environment*, e não os do repositório: assim nenhum pull request e
nenhum outro workflow consegue lê-los. Eles são entregues a um único comando, já
compilado, em duas etapas do `release.yml`.

Para conferir no seu computador:

```sh
read -rs RUSTCLIPPER_UPDATE_SIGNING_PASSWORD && export RUSTCLIPPER_UPDATE_SIGNING_PASSWORD
RUSTCLIPPER_UPDATE_SIGNING_KEY=$(cat ~/chaves/rustclipper.key) cargo xtask keys check
```

```powershell
$env:RUSTCLIPPER_UPDATE_SIGNING_PASSWORD = Read-Host -MaskInput
$env:RUSTCLIPPER_UPDATE_SIGNING_KEY = Get-Content -Raw $HOME\chaves\rustclipper.key
cargo xtask keys check
Remove-Item Env:RUSTCLIPPER_UPDATE_SIGNING_*
```

## Cópia de segurança

Guarde o arquivo da chave e a senha em lugares diferentes, fora deste computador:
por exemplo, o arquivo em um pendrive e a senha em um gerenciador. O GitHub não
mostra um secret de volta. **Sem a chave, quem já instalou não recebe mais
atualizações automáticas** e precisa instalar a próxima versão à mão.

## Trocar a chave

1. Rode `keys generate` com outro nome de arquivo. As duas chaves públicas ficam em
   `release.pub`.
2. Publique uma versão ainda assinada com a chave **antiga**. Quem atualizar passa
   a confiar nas duas.
3. Troque os secrets. As versões seguintes são assinadas com a nova.
4. Depois de algumas versões, retire a linha da antiga. Quem ficou numa versão
   anterior ao passo 2 terá de atualizar à mão.

## Se a chave vazar

1. Apague os secrets do environment `release` e desative o workflow **Publicação**.
2. Veja em Releases e no registro de atividades se algo foi publicado. O programa
   só baixa do repositório oficial, então quem tem a chave ainda precisa conseguir
   publicar nele. Troque a senha da conta e revise tokens e colaboradores.
3. Gere uma chave nova, **apague** a antiga de `release.pub` e publique uma versão.
4. Avise nas notas e no README que essa versão precisa ser instalada à mão. Não use
   a chave vazada para facilitar a passagem.

Não há revogação à distância: uma cópia instalada confia nas chaves com que foi
compilada até ser atualizada.

## Chaves de teste

`keys generate --test` cria uma chave sem senha, mostra a pública e não altera
`release.pub`. Só executáveis compilados com o recurso `test-server` aceitam uma
chave de fora, e esses não podem ser empacotados para publicação.

## Assinatura do Windows (Authenticode)

É independente da anterior e serve para o Windows reconhecer o autor e o
SmartScreen avisar menos. Exige um certificado pago, que o projeto não tem. Com um
arquivo `.pfx`, `packaging/windows/build.sh` assina os executáveis e o instalador
se `WINDOWS_CERTIFICATE_FILE` e `WINDOWS_CERTIFICATE_PASSWORD` estiverem definidas
e o `osslsigncode` instalado. Isso acontece antes do cálculo dos resumos.

O `release.yml` ainda não passa essas variáveis, e a assinatura não foi testada com
um certificado real.
