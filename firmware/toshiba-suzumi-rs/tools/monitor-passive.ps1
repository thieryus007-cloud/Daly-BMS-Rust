<#
.SYNOPSIS
    Écoute série PASSIVE de l'ESP32 (aucun reset) — capture ce que la carte
    émet pendant qu'elle tourne (ex. déroulé d'une OTA déclenchée par MQTT).

.DESCRIPTION
    Contrairement à flash-and-monitor.ps1 -Action reset, ce script n'envoie
    AUCUNE impulsion RTS/DTR : DTR et RTS restent à false dès l'ouverture,
    donc la carte n'est pas redémarrée et l'événement observé n'est pas
    effacé par un reboot. Chaque ligne est horodatée (heure PC) dans le log.

.EXAMPLE
    .\monitor-passive.ps1 -Seconds 180
#>
param(
    [string]$Port = 'COM6',
    [int]$Seconds = 120,
    [string]$NodeName = 'Shorai-31'
)

$ErrorActionPreference = 'Stop'
$LogDir = Join-Path $PSScriptRoot 'logs'
New-Item -ItemType Directory -Force $LogDir | Out-Null
$LogFile = Join-Path $LogDir ("{0}-{1}-passive.log" -f (Get-Date -Format 'yyyyMMdd-HHmmss'), $NodeName)

$sp = New-Object System.IO.Ports.SerialPort $Port, 115200, ([System.IO.Ports.Parity]::None), 8, ([System.IO.Ports.StopBits]::One)
$sp.DtrEnable = $false
$sp.RtsEnable = $false
$sp.ReadTimeout = 500
$sp.Encoding = [System.Text.Encoding]::UTF8
$sp.Open()
$writer = New-Object System.IO.StreamWriter($LogFile, $false, [System.Text.Encoding]::UTF8)
try {
    $sw = [System.Diagnostics.Stopwatch]::StartNew()
    $pending = ''
    while ($sw.Elapsed.TotalSeconds -lt $Seconds) {
        $chunk = $sp.ReadExisting()
        if ($chunk) {
            $pending += $chunk
            $parts = $pending -split "`n"
            $pending = $parts[-1]
            # Pas de ligne complète reçue : rien à écrire (attention, 0..-1 en
            # PowerShell vaut @(0,-1) et réécrirait le fragment en double).
            if ($parts.Count -lt 2) { continue }
            foreach ($l in $parts[0..($parts.Count - 2)]) {
                $line = "{0} {1}" -f (Get-Date -Format 'HH:mm:ss.fff'), $l.TrimEnd("`r")
                $writer.WriteLine($line)
                Write-Output $line
            }
            $writer.Flush()
        }
        Start-Sleep -Milliseconds 50
    }
    if ($pending) { $writer.WriteLine("{0} {1}" -f (Get-Date -Format 'HH:mm:ss.fff'), $pending) }
} finally {
    $writer.Close()
    $sp.Close()
}
Write-Output "Log : $LogFile"
