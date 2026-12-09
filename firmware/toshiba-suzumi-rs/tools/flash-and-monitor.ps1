<#
.SYNOPSIS
    Build, flash et monitore le firmware ESP32 (toshiba-suzumi-rs) sur Windows.

.DESCRIPTION
    Remplace la séquence manuelle retapée pendant le debug initial (build avec
    env vars, flash en maintenant BOOT, reset logiciel par impulsion RTS,
    capture série) par un seul script réutilisable — y compris pour dupliquer
    sur les 2 autres unités (Shorai-32 / Shorai-33).

    Le mot de passe WiFi n'est JAMAIS écrit dans ce fichier (règle projet #12,
    voir src/main.rs) : il est lu depuis $env:WIFI_PASS si déjà présent,
    sinon demandé de façon interactive (saisie masquée) et non journalisé.

    Nécessite : export-esp.ps1 (toolchain Rust ESP, voir docs/toshiba-suzumi-rs-plan.md §16),
    espflash, cargo +esp. Carte visée : ESP32-WROOM-32U (bouton EN non
    fonctionnel sur l'unité de test actuelle → reset fait par impulsion RTS
    logicielle, pas par le bouton physique).

.PARAMETER Action
    build   : compile seulement (release, feature esp32).
    flash   : flashe le dernier binaire compilé (demande de maintenir BOOT).
    reset   : reset logiciel (impulsion RTS) + capture série, sans flasher.
    all     : build puis flash puis reset+monitor (défaut).

.PARAMETER NodeName
    Identité du nœud compilée en dur (option_env!("NODE_NAME")). Shorai-31 par
    défaut (1ère unité) ; passer Shorai-32 / Shorai-33 pour les 2 autres.

.PARAMETER Port
    Port série de la carte (COM6 par défaut sur ce poste).

.PARAMETER MonitorSeconds
    Durée de capture série après le reset (20 s par défaut).

.PARAMETER ExportEspPath
    Chemin du script export-esp.ps1 généré par espup (toolchain Rust ESP).

.PARAMETER TargetDir
    Répertoire de build court (contrainte MAX_PATH Windows), C:\t par défaut.

.EXAMPLE
    .\flash-and-monitor.ps1 -NodeName Shorai-31
    # build + flash + reset + 20s de capture série pour l'unité 1

.EXAMPLE
    .\flash-and-monitor.ps1 -Action reset -MonitorSeconds 60
    # juste reset + 60s de capture, sans rebuild/reflash (debug en cours)
#>
param(
    [ValidateSet('build', 'flash', 'reset', 'all')]
    [string]$Action = 'all',

    [string]$NodeName = 'Shorai-31',

    [string]$WifiPass,

    # Build destinée à l'OTA : aucun mot de passe compilé, le firmware relit
    # celui enregistré en NVS par le firmware précédent (voir src/wifi.rs).
    # NE PAS utiliser pour le premier flash USB d'une carte neuve (NVS vide).
    [switch]$SansMotDePasse,

    [string]$Port = 'COM6',

    [int]$MonitorSeconds = 20,

    [string]$ExportEspPath = 'C:\Users\thier\export-esp.ps1',

    [string]$TargetDir = 'C:\t'
)

$ErrorActionPreference = 'Stop'

$FirmwareDir = Split-Path -Parent $PSScriptRoot
$BinaryPath = Join-Path $TargetDir 'xtensa-esp32-espidf\release\toshiba-suzumi-rs'
$LogDir = Join-Path $PSScriptRoot 'logs'

function Resolve-WifiPass {
    if ($WifiPass) { return $WifiPass }
    if ($env:WIFI_PASS) { return $env:WIFI_PASS }
    $secure = Read-Host -Prompt "Mot de passe WiFi (saisie masquee, non journalisee)" -AsSecureString
    $bstr = [Runtime.InteropServices.Marshal]::SecureStringToBSTR($secure)
    try {
        return [Runtime.InteropServices.Marshal]::PtrToStringAuto($bstr)
    } finally {
        [Runtime.InteropServices.Marshal]::ZeroFreeBSTR($bstr)
    }
}

function Invoke-Build {
    Write-Host "== BUILD ($NodeName) ==" -ForegroundColor Cyan
    Push-Location $FirmwareDir
    try {
        . $ExportEspPath
        if ($SansMotDePasse) {
            Remove-Item Env:\WIFI_PASS -ErrorAction SilentlyContinue
            Write-Host "Build OTA : mot de passe WiFi relu en NVS par le firmware (pas de WIFI_PASS)" -ForegroundColor Yellow
        } else {
            $env:WIFI_PASS = Resolve-WifiPass
        }
        $env:NODE_NAME = $NodeName
        # Chemin ABSOLU requis (voir sdkconfig.defaults) : sans cette variable,
        # le script de build d'esp-idf-sys ignore silencieusement
        # sdkconfig.defaults (table de partitions OTA, flash 4 MB, stack 8192) —
        # confirmé ne PAS se propager depuis .cargo/config.toml, donc fixé ici.
        $env:ESP_IDF_SDKCONFIG_DEFAULTS = Join-Path $FirmwareDir 'sdkconfig.defaults'
        cargo +esp build --features esp32 --target xtensa-esp32-espidf --release --target-dir $TargetDir
        if ($LASTEXITCODE -ne 0) { throw "cargo build a échoué (exit $LASTEXITCODE)" }
    } finally {
        Remove-Item Env:\WIFI_PASS -ErrorAction SilentlyContinue
        Remove-Item Env:\ESP_IDF_SDKCONFIG_DEFAULTS -ErrorAction SilentlyContinue
        Pop-Location
    }
    Write-Host "Build OK : $BinaryPath" -ForegroundColor Green
}

function Invoke-Flash {
    if (-not (Test-Path $BinaryPath)) {
        throw "Binaire introuvable ($BinaryPath) — lancer -Action build d'abord."
    }
    Write-Host "== FLASH ($Port) ==" -ForegroundColor Cyan
    Write-Host ">>> MAINTENEZ LE BOUTON BOOT ENFONCE MAINTENANT <<<" -ForegroundColor Yellow
    Read-Host "Appuyez sur Entree UNE FOIS BOOT MAINTENU (la commande part immediatement)"
    Push-Location $FirmwareDir
    try {
        . $ExportEspPath
        $partitionsCsv = Join-Path $FirmwareDir 'partitions.csv'
        espflash flash --port $Port --partition-table $partitionsCsv $BinaryPath
        if ($LASTEXITCODE -ne 0) { throw "espflash a échoué (exit $LASTEXITCODE)" }
    } finally {
        Pop-Location
    }
    Write-Host "Flash OK — vous pouvez relacher BOOT." -ForegroundColor Green
}

function Invoke-ResetAndMonitor {
    Write-Host "== RESET logiciel (impulsion RTS) + capture $MonitorSeconds s ==" -ForegroundColor Cyan
    $serialPort = New-Object System.IO.Ports.SerialPort $Port, 115200, ([System.IO.Ports.Parity]::None), 8, ([System.IO.Ports.StopBits]::One)
    $serialPort.ReadTimeout = 500
    $serialPort.Encoding = [System.Text.Encoding]::UTF8
    $serialPort.Open()
    try {
        # Bouton EN physique non fonctionnel sur cette carte : reset simulé par
        # impulsion RTS (comportement equivalent à --before reset d'esptool).
        $serialPort.DtrEnable = $false
        $serialPort.RtsEnable = $true
        Start-Sleep -Milliseconds 150
        $serialPort.RtsEnable = $false

        $sw = [System.Diagnostics.Stopwatch]::StartNew()
        $buffer = New-Object System.Text.StringBuilder
        while ($sw.Elapsed.TotalSeconds -lt $MonitorSeconds) {
            try { $chunk = $serialPort.ReadExisting() } catch { $chunk = '' }
            if ($chunk) {
                [Console]::Out.Write($chunk)
                [void]$buffer.Append($chunk)
            }
            Start-Sleep -Milliseconds 100
        }
    } finally {
        $serialPort.Close()
    }

    if (-not (Test-Path $LogDir)) { New-Item -ItemType Directory -Path $LogDir | Out-Null }
    $logFile = Join-Path $LogDir "$(Get-Date -Format 'yyyyMMdd-HHmmss')-$NodeName.log"
    $buffer.ToString() | Set-Content -Path $logFile -Encoding utf8
    Write-Host "`nCapture enregistree : $logFile" -ForegroundColor Green
}

switch ($Action) {
    'build' { Invoke-Build }
    'flash' { Invoke-Flash }
    'reset' { Invoke-ResetAndMonitor }
    'all' {
        Invoke-Build
        Invoke-Flash
        Invoke-ResetAndMonitor
    }
}
