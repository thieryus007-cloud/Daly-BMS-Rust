<#
.SYNOPSIS
    Déploie par OTA (réseau, sans USB ni bouton BOOT) un firmware déjà compilé
    sur une unité Toshiba Shorai-3x, et vérifie le résultat par MQTT.

.DESCRIPTION
    1. Convertit l'ELF en image app-only (espflash save-image, format exigé par
       esp_ota_write — PAS l'ELF brut, PAS une image fusionnée).
    2. Copie l'image sur le Pi5 (/srv/ota/toshiba/<node>.bin) et compare le
       SHA-256 local/distant.
    3. Relève l'identité firmware actuelle (topic <base>/firmware, retained).
    4. Publie l'URL sur <base>/ota (NON retenu : un message retenu serait
       rejoué à chaque reconnexion MQTT de l'unité).
    5. Suit <base>/ota/status jusqu'à "done …" ou "error …", puis attend la
       nouvelle identité sur <base>/firmware et vérifie que le slot a changé.

    Accès Pi5 par la clé SSH dédiée (aucun mot de passe). Ne touche à aucun
    service de production du Pi5 : écrit uniquement dans /srv/ota/toshiba.

.PARAMETER NodeName
    Unité visée (Shorai-31 par défaut).

.PARAMETER Elf
    ELF compilé (par défaut C:\t\xtensa-esp32-espidf\release\toshiba-suzumi-rs,
    produit par flash-and-monitor.ps1 -Action build).

.EXAMPLE
    .\ota-deploy.ps1 -NodeName Shorai-31
#>
param(
    [string]$NodeName = 'Shorai-31',
    [string]$Elf = 'C:\t\xtensa-esp32-espidf\release\toshiba-suzumi-rs',
    [string]$Pi5 = 'pi5compute@192.168.1.141',
    [string]$OtaHost = '192.168.1.141',
    [int]$OtaPort = 8099,
    [string]$SshKey = "$env:USERPROFILE\.ssh\id_ed25519_pi5",
    [string]$ExportEspPath = 'C:\Users\thier\export-esp.ps1',
    # Mesuré le 09/12/2026 : 13 à 21 min (OTA de 1,19 Mo) selon le débit WiFi de l'unité.
    [int]$TimeoutSeconds = 2400
)

$ErrorActionPreference = 'Stop'
$base = "santuario/toshiba/$NodeName"
$binName = "$NodeName.bin"
$sshArgs = @('-i', $SshKey, '-o', 'BatchMode=yes', '-o', 'ConnectTimeout=10')

# Outils natifs (espflash, ssh, scp) : jugés sur leur code de sortie seulement.
# Sous PowerShell 5.1 avec ErrorActionPreference=Stop, une simple ligne
# d'information écrite sur stderr (espflash « Image successfully saved! »)
# deviendrait sinon une erreur bloquante.
function Invoke-Native([scriptblock]$block, [string]$what) {
    $ErrorActionPreference = 'Continue'
    $out = & $block 2>&1 | ForEach-Object { "$_" }
    if ($LASTEXITCODE -ne 0) { throw "$what a échoué (exit $LASTEXITCODE) : $($out -join ' | ')" }
    return $out
}

function Invoke-Pi5([string]$cmd) {
    return Invoke-Native { ssh @sshArgs $Pi5 $cmd } "commande Pi5 « $cmd »"
}

if (-not (Test-Path $Elf)) { throw "ELF introuvable : $Elf" }
$elfItem = Get-Item $Elf
Write-Host "== ELF : $($elfItem.FullName) ($($elfItem.Length) o, $($elfItem.LastWriteTime))" -ForegroundColor Cyan

# 1. Image app-only
$bin = Join-Path $env:TEMP $binName
. $ExportEspPath
Invoke-Native { espflash save-image --chip esp32 --flash-mode dio --flash-freq 40mhz --flash-size 4mb $Elf $bin } 'espflash save-image' | Out-Null
$localSha = (Get-FileHash $bin -Algorithm SHA256).Hash.ToLower()
$size = (Get-Item $bin).Length
if ($size -gt 0x180000) { throw "image $size o > slot OTA (0x180000)" }
Write-Host "== Image : $size o, sha256 $localSha"

# 2. Copie + vérification
Invoke-Native { scp @sshArgs $bin "${Pi5}:/srv/ota/toshiba/$binName.tmp" } 'scp' | Out-Null
Invoke-Pi5 "mv -f /srv/ota/toshiba/$binName.tmp /srv/ota/toshiba/$binName" | Out-Null
$remoteSha = ((Invoke-Pi5 "sha256sum /srv/ota/toshiba/$binName") -split '\s+')[0]
if ($remoteSha -ne $localSha) { throw "SHA-256 différent sur le Pi5 ($remoteSha)" }
Write-Host "== Copie Pi5 OK (sha256 identique)" -ForegroundColor Green

# 3. Identité actuelle
$before = Invoke-Pi5 "timeout 3 mosquitto_sub -h 127.0.0.1 -t '$base/firmware' -C 1 2>/dev/null || true"
Write-Host "== Firmware avant : $(if ($before) { $before } else { '(non publié — firmware antérieur au topic firmware)' })"

# 4 + 5. Déclenchement et suivi (le suivi est lancé AVANT la publication)
$url = "http://${OtaHost}:${OtaPort}/$binName"
Write-Host "== OTA : $url" -ForegroundColor Cyan
$watch = @"
timeout $TimeoutSeconds mosquitto_sub -h 127.0.0.1 -v -t '$base/ota/status' -t '$base/availability' -t '$base/firmware' -F '%I %t %p' &
W=`$!
sleep 1
mosquitto_pub -h 127.0.0.1 -q 1 -t '$base/ota' -m '$url'
wait `$W
"@
# Script CRLF (checkout Windows) : sans ça bash reçoit « sleep 1\r », le suivi
# ne démarre pas avant la publication et `wait` échoue.
$watch = $watch -replace "`r", ''
$proc = Start-Process -FilePath ssh -ArgumentList ($sshArgs + @($Pi5, $watch)) -NoNewWindow -PassThru -RedirectStandardOutput "$bin.watch.log"
$deadline = (Get-Date).AddSeconds($TimeoutSeconds)
$shown = 0; $result = $null; $doneSeen = $false
while ((Get-Date) -lt $deadline -and -not $proc.HasExited) {
    Start-Sleep -Seconds 2
    $lines = @(Get-Content "$bin.watch.log" -ErrorAction SilentlyContinue)
    for ($i = $shown; $i -lt $lines.Count; $i++) {
        $l = $lines[$i]; Write-Host "   $l"
        if ($l -match '/ota/status error') { $result = 'ERREUR' }
        if ($l -match '/ota/status done') { $doneSeen = $true }
        # Identité publiée différente de celle d'avant = le nouveau firmware a
        # démarré et s'est reconnecté. Si aucune identité n'existait (firmware
        # antérieur au topic, qui ne publie pas non plus "done"), toute
        # identité reçue est nouvelle.
        if ($l -match '/firmware ' -and (-not $before -or ($doneSeen -and $l -notmatch [regex]::Escape("$before")))) { $result = 'OK' }
    }
    $shown = $lines.Count
    if ($result) { break }
}
if (-not $proc.HasExited) { Stop-Process -Id $proc.Id -Force -ErrorAction SilentlyContinue }
Remove-Item $bin, "$bin.watch.log" -ErrorAction SilentlyContinue

switch ($result) {
    'OK'     { Write-Host "== OTA RÉUSSIE : nouvelle identité firmware publiée après redémarrage." -ForegroundColor Green }
    'ERREUR' { throw "OTA en échec (voir la ligne 'error' ci-dessus) — le firmware précédent tourne toujours." }
    default  { throw "Pas de confirmation dans les $TimeoutSeconds s (voir le déroulé ci-dessus)." }
}
