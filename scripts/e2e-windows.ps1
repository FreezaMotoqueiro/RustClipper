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

    $r = Run @('recording', 'start')
    if ($r.Code -eq 0) {
        Start-Sleep 6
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

Start-Process (Join-Path $dir 'Uninstall.exe') '/S' -Wait
for ($i = 0; $i -lt 40 -and (Test-Path $exe); $i++) { Start-Sleep -Milliseconds 500 }
if (Test-Path $exe) { throw 'o desinstalador deixou o executável' }
Write-Host 'TUDO CERTO'
