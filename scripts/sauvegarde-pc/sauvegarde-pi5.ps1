# PC Windows : rapatrie chaque jour la sauvegarde du Pi5, la contrôle, garde les dernières (voir README.md).
#   powershell -ExecutionPolicy Bypass -File sauvegarde-pi5.ps1              une copie, maintenant
#   powershell -ExecutionPolicy Bypass -File sauvegarde-pi5.ps1 -Planifier   tâche quotidienne à 09:00
param([switch]$Planifier, [string]$Dossier = "$env:USERPROFILE\sauvegarde-pi5\quotidien",
      [int]$Configs = 14, [int]$Historiques = 3, [int]$LibreMinGo = 10)
$ErrorActionPreference = 'Stop'
$Tache = 'Sauvegarde Pi5'

if ($Planifier) {
    $action = New-ScheduledTaskAction -Execute 'powershell.exe' -Argument "-NoProfile -WindowStyle Hidden -ExecutionPolicy Bypass -File `"$PSCommandPath`""
    $reglages = New-ScheduledTaskSettingsSet -StartWhenAvailable -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries `
        -ExecutionTimeLimit (New-TimeSpan -Hours 1) -RestartCount 3 -RestartInterval (New-TimeSpan -Minutes 30)
    Register-ScheduledTask -TaskName $Tache -Action $action -Trigger (New-ScheduledTaskTrigger -Daily -At '09:00') -Settings $reglages -Force | Out-Null
    Get-ScheduledTaskInfo -TaskName $Tache | Select-Object TaskName, NextRunTime
    exit 0
}

$Pi = 'pi5compute@192.168.1.141'
$Cle = "$env:USERPROFILE\.ssh\id_ed25519_pi5"
$Ssh = "$env:SystemRoot\System32\OpenSSH\ssh.exe"
$Scp = "$env:SystemRoot\System32\OpenSSH\scp.exe"
$Tar = "$env:SystemRoot\System32\tar.exe"
$Options = @('-q', '-i', $Cle, '-o', 'BatchMode=yes', '-o', 'ConnectTimeout=15', '-o', 'ServerAliveInterval=30')
$Partiel = Join-Path $Dossier 'en-cours'

function Journal($texte) {
    "$(Get-Date -Format 'yyyy-MM-dd HH:mm:ss')  $texte" | Tee-Object -FilePath (Join-Path $Dossier 'journal.txt') -Append
}
function Prevenir($texte) {
    # Notification Windows : un échec ne doit pas rester muet.
    $null = [Windows.UI.Notifications.ToastNotificationManager, Windows.UI.Notifications, ContentType = WindowsRuntime]
    $x = [Windows.UI.Notifications.ToastNotificationManager]::GetTemplateContent([Windows.UI.Notifications.ToastTemplateType]::ToastText02)
    $t = $x.GetElementsByTagName('text')
    $null = $t.Item(0).AppendChild($x.CreateTextNode('Sauvegarde du Pi5 : échec'))
    $null = $t.Item(1).AppendChild($x.CreateTextNode($texte))
    $app = '{1AC14E77-02E7-4E5D-B744-2EB1AE5198B7}\WindowsPowerShell\v1.0\powershell.exe'
    [Windows.UI.Notifications.ToastNotificationManager]::CreateToastNotifier($app).Show([Windows.UI.Notifications.ToastNotification]::new($x))
}
function Garder($motif, $nombre) {
    Get-ChildItem $Dossier -Filter $motif | Sort-Object Name -Descending | Select-Object -Skip $nombre | ForEach-Object {
        Remove-Item $_.FullName; Journal "ancienne copie effacée : $($_.Name)"
    }
}

New-Item -ItemType Directory -Force $Dossier | Out-Null
try {
    $libre = [math]::Round((Get-PSDrive ($Dossier.Substring(0, 1))).Free / 1GB, 1)
    if ($libre -lt $LibreMinGo) { throw "il reste $libre Go sur le disque du PC, il en faut $LibreMinGo" }
    if (Test-Path $Partiel) { Remove-Item -Recurse $Partiel }
    New-Item -ItemType Directory $Partiel | Out-Null

    $connu = Get-ChildItem $Dossier -Filter 'historique-*.tar.zst' | Sort-Object Name | Select-Object -Last 1 -ExpandProperty Name
    $sortie = & $Ssh @Options $Pi "sudo /usr/local/bin/preparer-copie-pc.sh $connu"
    if ($LASTEXITCODE -ne 0) { throw "préparation sur le Pi5 : $($sortie | Select-Object -Last 1)" }
    $attendus = @($sortie | Where-Object { $_ -match '^[0-9a-f]{64}  \S+\.tar\.zst$' })
    if (-not ($attendus -match 'config-')) { throw 'le Pi5 n''a rien préparé' }

    foreach ($ligne in $attendus) {
        $empreinte, $nom = $ligne -split '  '
        & $Scp @Options "${Pi}:/mnt/nvme/daly-bms/copie-pc/$nom" "$Partiel\$nom"
        if ($LASTEXITCODE -ne 0) { throw "transfert de $nom" }
        if ((Get-FileHash "$Partiel\$nom" -Algorithm SHA256).Hash -ne $empreinte) { throw "$nom : empreinte différente de celle du Pi5" }
        $fichiers = @(& $Tar -tf "$Partiel\$nom").Count
        if ($LASTEXITCODE -ne 0 -or $fichiers -eq 0) { throw "$nom : archive illisible" }
        Move-Item "$Partiel\$nom" $Dossier
        Journal "$nom : $([math]::Round((Get-Item "$Dossier\$nom").Length / 1MB)) Mo, $fichiers fichier(s), empreinte identique, relue"
    }
    if ($connu -and -not ($attendus -match 'historique-')) { Journal "historique inchangé depuis $connu" }
    Remove-Item -Recurse $Partiel
    $null = & $Ssh @Options $Pi 'sudo /usr/local/bin/preparer-copie-pc.sh --nettoyer'
    Garder 'config-*.tar.zst' $Configs
    Garder 'historique-*.tar.zst' $Historiques
    Journal 'terminé'
} catch {
    Journal "ÉCHEC : $_"
    Prevenir "$_"
    exit 1
}
