# Copie quotidienne du Pi5 vers un PC Windows

Chaque nuit, vers 04:15, le Pi5 copie l'historique et relit la copie (`daly-bms-backup.timer`,
`scripts/backup-redb.sh`). Chaque jour à 09:00, ou dès que le PC est allumé, le PC vient chercher :

| Archive | Contenu | Gardées |
|---|---|---|
| `config-<date>.tar.zst` (`scripts/backup-config.sh`) | `/etc`, programmes et pages installés, bases SQLite (automatismes, alertes, événements, musique, Grafana…), clés de la passerelle Matter, liste des paquets et des services | 14 |
| `historique-<date>.tar.zst` | la dernière copie relue de l'historique (`metrics.redb`) | 3 |

Pour chaque archive : empreinte SHA-256 comparée à celle du Pi5, puis archive relue en entier. Un échec
affiche une notification Windows et s'écrit dans `journal.txt`. Rien n'est copié s'il reste moins de
10 Go sur le PC.

**Pas dans la copie** : les fichiers de musique, l'identité Tailscale (la machine se relie de nouveau),
l'image complète du disque (`docs/PLAN-changement-boitier-cm5.md`).

**Ces archives contiennent des mots de passe et des clés** : elles restent dans le profil Windows, jamais
dans un dépôt ni un dossier partagé.

## Installation

```bash
# Pi5
sudo install -m 755 scripts/backup-config.sh scripts/sauvegarde-pc/preparer-copie-pc.sh /usr/local/bin/
```

```powershell
# PC : clé SSH du Pi5 dans %USERPROFILE%\.ssh\id_ed25519_pi5
Copy-Item scripts\sauvegarde-pc\sauvegarde-pi5.ps1 $env:USERPROFILE\sauvegarde-pi5\
powershell -ExecutionPolicy Bypass -File $env:USERPROFILE\sauvegarde-pi5\sauvegarde-pi5.ps1             # une copie
powershell -ExecutionPolicy Bypass -File $env:USERPROFILE\sauvegarde-pi5\sauvegarde-pi5.ps1 -Planifier  # tous les jours
```

Les copies arrivent dans `%USERPROFILE%\sauvegarde-pi5\quotidien`. Retour :
`Unregister-ScheduledTask 'Sauvegarde Pi5'`.

## Restaurer

```bash
# L'historique, depuis le PC (tar de Windows lit le format zstd)
tar -xf historique-<date>.tar.zst                  # donne metrics.redb.<date>
scp metrics.redb.<date> pi5compute@<pi5>:/mnt/nvme/daly-bms/
# Sur le Pi5
sudo systemctl stop daly-bms
cd /mnt/nvme/daly-bms && sudo mv metrics.redb metrics.redb.avant-restauration && sudo mv metrics.redb.<date> metrics.redb
sudo chown dalybms:dalybms metrics.redb && sudo systemctl start daly-bms

# Un fichier ou une base : lister, puis extraire
tar -tf config-<date>.tar.zst
tar -xf config-<date>.tar.zst bases/var/lib/home-rules/home-rules.db
```
