# Instala em silêncio, confere a linha de comando, grava a tela quando o
# computador permite e desinstala.
param([Parameter(Mandatory)][string]$Setup)
$ErrorActionPreference = 'Stop'
$dir = Join-Path $env:TEMP 'RustClipperTeste'
$env:RUSTCLIPPER_HOME = Join-Path $env:TEMP 'rustclipper-dados'
$exe = Join-Path $dir 'RustClipper.exe'

function Run([string[]]$Arguments, [int]$Seconds = 60) {
    $out = New-TemporaryFile; $err = New-TemporaryFile
    $p = Start-Process $exe $Arguments -PassThru -NoNewWindow -RedirectStandardOutput $out -RedirectStandardError $err
    $null = $p.Handle
    if (-not $p.WaitForExit($Seconds * 1000)) { $p.Kill(); throw "tempo esgotado: $Arguments" }
    [pscustomobject]@{ Code = $p.ExitCode; Out = (Get-Content $out -Raw); Err = (Get-Content $err -Raw) }
}
function Need($Result, [string]$What) {
    Write-Host "== $What`n$($Result.Out)$($Result.Err)"
    if ($Result.Code -ne 0) { throw "$What terminou com código $($Result.Code)" }
}

Start-Process (Resolve-Path $Setup) "/S /D=$dir" -Wait
if (-not (Test-Path $exe)) { throw 'o instalador não criou o executável' }
$menu = Join-Path ([Environment]::GetFolderPath('Programs')) 'RustClipper.lnk'
$desktop = Join-Path ([Environment]::GetFolderPath('Desktop')) 'RustClipper.lnk'
$run = 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
function Startup { (Get-ItemProperty $run -ErrorAction Ignore).RustClipper }
$r = Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Uninstall\RustClipper'
Write-Host "== lista de programas: $($r.DisplayName) $($r.DisplayVersion), $($r.Publisher), $($r.EstimatedSize) KB"
if (-not $r.Publisher -or -not $r.DisplayIcon -or -not $r.UninstallString) { throw 'lista de programas incompleta' }
if ($r.EstimatedSize -lt 50000) { throw 'tamanho estimado' }
$shortcut = (New-Object -ComObject WScript.Shell).CreateShortcut($menu)
# O Windows devolve o caminho longo, e TEMP pode ser o curto (RUNNER~1).
if ($shortcut.TargetPath -notlike '*\RustClipperTeste\RustClipper.exe') { throw "atalho do menu Iniciar: $($shortcut.TargetPath)" }
if (Test-Path $desktop) { throw 'criou o atalho da área de trabalho sem perguntar' }
if (Startup) { throw 'ligou a inicialização automática sem perguntar' }
Need (Run '--version') 'versão'
Need (Run @('probe-encoders', 'svtav1enc')) 'AV1 pela CPU'

New-Item -ItemType Directory -Force (Join-Path $env:RUSTCLIPPER_HOME 'config') | Out-Null
@'
schema = 1
first_run_done = true
detect_games = false
[video]
fps = 30
[startup]
with_system = false
replay_on_start = false
'@ | Set-Content -Encoding utf8NoBOM (Join-Path $env:RUSTCLIPPER_HOME 'config/settings.toml')

$env:GST_DEBUG = '2'
$env:GST_DEBUG_NO_COLOR = '1'
$env:GST_DEBUG_FILE = Join-Path $env:TEMP 'gst.log'
$daemon = Start-Process $exe 'daemon' -PassThru
$null = $daemon.Handle
$log = Join-Path $env:RUSTCLIPPER_HOME 'state/logs/captura.log'
try {
    $ready = $false
    for ($i = 0; $i -lt 120 -and -not $ready; $i++) {
        Start-Sleep -Milliseconds 500
        $s = Run @('status', '--json')
        $ready = $s.Code -eq 0 -and $s.Out -match '"encoders_ready": true'
    }
    if (-not $ready) { Write-Host "última resposta ($($s.Code)): $($s.Out)$($s.Err)"; throw 'o processo de captura não respondeu' }
    Need (Run 'monitors') 'monitores'
    Need (Run 'encoders') 'codificadores'

    # Sem replay nem gravação. O leitor de PNG do .NET confere o arquivo.
    Add-Type -AssemblyName System.Drawing, System.Windows.Forms
    function Shot([string[]]$Arguments) {
        $r = Run (@('screenshot') + $Arguments)
        Need $r "captura de tela $Arguments"
        $file = ($r.Out -split "`r?`n")[0]
        $image = [System.Drawing.Bitmap]::new($file)
        Write-Host "imagem: $($image.Width)x$($image.Height), $((Get-Item $file).Length) bytes, alfa $($image.GetPixel(0, 0).A)"
        $colors = @{}
        for ($x = 0; $x -lt $image.Width; $x += 16) { for ($y = 0; $y -lt $image.Height; $y += 16) { $colors[$image.GetPixel($x, $y).ToArgb()] = 1 } }
        Write-Host "cores na amostra: $($colors.Count)"
        if ($image.Width -lt 640 -or $image.GetPixel(0, 0).A -ne 255) { throw 'imagem inválida' }
        if ($colors.Count -lt 2) { throw 'imagem vazia' }
        $image.Dispose()
    }
    Shot @()
    Shot @('--fullscreen')
    Shot @('--monitor', '1')
    if ((Run @('screenshot', '--monitor', '9')).Code -eq 0) { throw 'capturou um monitor que não existe' }

    Write-Host '== seleção de área cancelada com Esc'
    $region = Start-Process $exe @('screenshot', '--region') -PassThru -NoNewWindow
    $null = $region.Handle
    $window = $null
    for ($i = 0; $i -lt 60 -and -not $window -and -not $region.HasExited; $i++) {
        Start-Sleep -Milliseconds 250
        $window = Get-Process RustClipper -ErrorAction Ignore | Where-Object MainWindowTitle -like 'RustClipper:*'
    }
    if ($window) {
        Start-Sleep 1
        [System.Windows.Forms.SendKeys]::SendWait('{ESC}')
        if (-not $region.WaitForExit(10000)) { $region.Kill(); throw 'Esc não fechou a seleção' }
        if ($region.ExitCode -ne 0) { throw "cancelar a seleção terminou com código $($region.ExitCode)" }
    } else {
        # Sem driver de vídeo não há OpenGL. Só esse motivo é aceito.
        $why = Join-Path $env:RUSTCLIPPER_HOME 'state/logs/selecao.log'
        Get-Content $why -ErrorAction Ignore | Write-Host
        if (-not (Select-String 'ERROR.*(OpenGL|glutin|glow)' $why -ErrorAction Ignore)) { throw 'a seleção não abriu' }
        Write-Warning 'sem OpenGL neste computador: a seleção de área continua sem validação no Windows'
    }
    $images = @(Get-ChildItem -Recurse $env:RUSTCLIPPER_HOME -Filter *.png)
    if ($images.Count -ne 3) { throw "esperava 3 imagens, há $($images.Count)" }
    if (-not (Select-String 'avisos próprios disponíveis.*hidden_from_capture: true' $log)) { throw 'avisos próprios indisponíveis' }

    if ((Run @('status', '--recording')).Code -eq 0) { throw 'gravação que não existe' }
    $r = Run @('recording', 'start')
    if ($r.Code -eq 0) {
        Start-Sleep 6
        Need (Run @('status', '--recording')) 'gravação ativa'
        Need (Run @('recording', 'stop')) 'parar gravação'
        Start-Sleep 2
    } else {
        Write-Warning "a gravação não começou neste computador: $($r.Err)"
    }
    Need (Run 'quit') 'encerrar'
    if (-not $daemon.WaitForExit(30000)) { throw 'o processo de captura não encerrou' }
    $videos = @(Get-ChildItem -Recurse $env:RUSTCLIPPER_HOME -Filter *.mp4)
    if ($videos) {
        $videos | ForEach-Object { Write-Host "vídeo: $($_.Name) $($_.Length) bytes" }
        if ($videos[0].Length -lt 10000) { throw 'vídeo pequeno demais' }
    } else {
        Write-Warning 'nenhum vídeo gravado: a captura continua sem validação neste computador'
    }
} finally {
    if (-not $daemon.HasExited) { $daemon.Kill() }
    if (Test-Path $log) { Write-Host '== captura.log'; Get-Content $log -Tail 60 }
    if (Test-Path $env:GST_DEBUG_FILE) { Write-Host '== gst.log'; Get-Content $env:GST_DEBUG_FILE -TotalCount 60 }
}

Write-Host '== instalar por cima mantém as escolhas'
Remove-Item $menu
New-Item -ItemType File $desktop | Out-Null
if (-not (Test-Path $run)) { New-Item $run | Out-Null }
Set-ItemProperty $run RustClipper 'escolha do usuário'
Set-Content (Join-Path $dir 'arquivo do usuário.txt') 'meu'
Start-Process (Resolve-Path $Setup) "/S /D=$dir" -Wait
if (Test-Path $menu) { throw 'recriou um atalho apagado' }
if (-not (Test-Path $desktop)) { throw 'apagou o atalho da área de trabalho' }
if ((Startup) -ne 'escolha do usuário') { throw 'mudou a inicialização automática' }
Need (Run '--version') 'versão depois de reparar'

Write-Host '== desinstalar'
Start-Process (Join-Path $dir 'Uninstall.exe') '/S' -Wait
for ($i = 0; $i -lt 40 -and (Test-Path $exe); $i++) { Start-Sleep -Milliseconds 500 }
if (Test-Path $exe) { throw 'o desinstalador deixou o executável' }
$left = @(Get-ChildItem $dir -Recurse -ErrorAction Ignore | ForEach-Object Name)
if ("$left" -ne 'arquivo do usuário.txt') { throw "sobrou: $left" }
if ((Test-Path $desktop) -or (Startup)) { throw 'sobrou atalho ou inicialização automática' }
if (-not (Test-Path (Join-Path $env:RUSTCLIPPER_HOME 'config/settings.toml'))) { throw 'apagou as configurações' }
Write-Host 'TUDO CERTO'
