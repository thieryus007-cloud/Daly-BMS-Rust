# PC Windows : remet la maison en route sur la carte de secours (docs/reprise-secours.md).
#   powershell -ExecutionPolicy Bypass -File reprise-pi5.ps1 hat       ancienne base avec son HAT RS485
#   powershell -ExecutionPolicy Bypass -File reprise-pi5.ps1 ipcbox    boîtier IPCBOX-CM5-A
# Le Pi5 en panne doit être éteint : la carte de secours prend son adresse.
param([Parameter(Mandatory)][ValidateSet('hat', 'ipcbox')][string]$Base,
      [string]$Dossier = "$env:USERPROFILE\sauvegarde-pi5\quotidien", [string]$Adresse = '192.168.1.141')
$ErrorActionPreference = 'Stop'
$Pi = "pi5compute@$Adresse"
$Options = @('-q', '-i', "$env:USERPROFILE\.ssh\id_ed25519_pi5", '-o', 'BatchMode=yes', '-o', 'ConnectTimeout=15', '-o', 'ServerAliveInterval=30')
$Ssh = "$env:SystemRoot\System32\OpenSSH\ssh.exe"
$Scp = "$env:SystemRoot\System32\OpenSSH\scp.exe"
$Debut = Get-Date
function Etape($texte) { Write-Host ("{0:mm\:ss}  {1}" -f ((Get-Date) - $Debut), $texte) }

$archives = foreach ($genre in 'config', 'historique') {
    Get-ChildItem $Dossier -Filter "$genre-*.tar.zst" | Sort-Object Name | Select-Object -Last 1
}
if (-not ($archives.Name -match '^config-')) { throw "aucune sauvegarde des réglages dans $Dossier" }
Etape "sauvegardes : $($archives.Name -join ', ')"

Etape "attente de la carte de secours à l'adresse $Adresse"
foreach ($essai in 1..40) {
    & $Ssh @Options $Pi 'true' 2> $null
    if ($LASTEXITCODE -eq 0) { break }
    if ($essai -eq 40) { throw 'la carte de secours ne répond pas : câble réseau, alimentation ?' }
    Start-Sleep 10
}
& $Ssh @Options $Pi 'sudo rm -rf /var/tmp/reprise-archives && install -d -m 700 /var/tmp/reprise-archives'
foreach ($a in $archives) {
    Etape "envoi de $($a.Name) ($([math]::Round($a.Length / 1MB)) Mo)"
    & $Scp @Options $a.FullName "${Pi}:/var/tmp/reprise-archives/"
    if ($LASTEXITCODE -ne 0) { throw "envoi de $($a.Name)" }
}
& $Scp @Options "$PSScriptRoot\reprise-secours.sh" "${Pi}:/var/tmp/reprise-archives/"
if ($LASTEXITCODE -ne 0) { throw 'envoi du script de reprise' }
Etape 'remise en place'
& $Ssh @Options $Pi "sudo bash /var/tmp/reprise-archives/reprise-secours.sh $Base /var/tmp/reprise-archives"
if ($LASTEXITCODE -ne 0) { throw 'la remise en place a échoué ; rien n''a été redémarré' }
Etape 'redémarrage'
& $Ssh @Options $Pi 'sudo rm -rf /var/tmp/reprise-archives; sudo systemctl reboot' 2> $null
Start-Sleep 45
foreach ($essai in 1..30) {
    & $Ssh @Options $Pi 'true' 2> $null
    if ($LASTEXITCODE -eq 0) { break }
    Start-Sleep 10
}
Etape 'contrôles'
& $Ssh @Options $Pi 'sleep 60; boitier-cm5.sh verifier'
Etape 'terminé'
