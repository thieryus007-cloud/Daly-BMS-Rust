# Reprise sur la carte de secours

But : si le Pi5 tombe en panne, la maison repart en moins d'une heure sur une autre carte.

## Ce qui est prêt

| Quoi | Où | Quand |
|---|---|---|
| Réglages, programmes, bases, appairages (HomeKit, Matter, Tailscale) | `config-<date>.tar.zst`, sur le NVMe et sur le PC | chaque nuit, et à 9 h vers le PC |
| Historique des mesures | `historique-<date>.tar.zst`, mêmes endroits | chaque nuit, et à 9 h vers le PC |
| Image complète du système | `pi5-sdcard-<date>.img.zst`, sur le NVMe | le dimanche à 3 h, relue en entier |
| La même image, hors du boîtier | dossier `Secours-Pi5` du disque Data500 (absent du partage réseau) | chaque dimanche, après l'image ; deux gardées, avec leur empreinte |

`config-<date>.tar.zst` contient des mots de passe : jamais dans le dépôt ni sur un partage.

## Préparer la carte de secours (une fois)

1. Brancher Data500 sur le PC et écrire l'image de `Secours-Pi5` sur l'eMMC du Compute Module 5, comme au
   changement de boîtier ([PLAN-changement-boitier-cm5.md](PLAN-changement-boitier-cm5.md)). Une image plus
   ancienne convient : les sauvegardes de chaque nuit se posent par-dessus.
2. La ranger **éteinte**, montée sur l'ancienne base avec son HAT RS485.

> **Ne jamais l'allumer sur le réseau pendant que le Pi5 tourne.** Les deux auraient la même adresse et les mêmes
> identités, et commanderaient les mêmes appareils. Pour l'essayer, éteindre d'abord le Pi5.

## Le jour de la panne

1. Éteindre le Pi5 en panne et débrancher son alimentation.
2. Passer sur la carte de secours : le câble réseau, les deux bus RS485, la clé Bluetooth et le disque Data500.
   - bus des compteurs (ATS, ET112, soleil) sur **RS485_0** ;
   - bus des BMS sur **RS485_1**.
3. Allumer la carte de secours.
4. Sur le PC :

   ```powershell
   powershell -ExecutionPolicy Bypass -File "$env:USERPROFILE\sauvegarde-pi5\reprise-pi5.ps1" hat
   ```

   Le script attend la carte, envoie les dernières sauvegardes, remet tout en place, redémarre et contrôle.
   Dans un boîtier IPCBOX-CM5-A, écrire `ipcbox` au lieu de `hat`.
5. Ouvrir l'application. Chaque ligne `NON` du contrôle dit ce qui manque.

Sans PC : copier les deux archives sur la carte, puis `sudo reprise-secours.sh hat <dossier>` et `sudo reboot`.

## Pendant la panne

- L'énergie continue : les onduleurs, les chargeurs et les BMS n'ont pas besoin du Pi5.
- Le chauffe-eau et les climatiseurs se commandent à la main ou par leur application.
- Les détecteurs de fumée et de fuite sonnent seuls. Le message sur le téléphone ne part plus.

## Ce qui est perdu

Les mesures prises depuis la dernière sauvegarde, soit un jour au plus, et la musique si le NVMe ne suit pas.

## Essais

| Essai | Résultat |
|---|---|
| Remise en place sur une copie du système, le 2 janvier 2027 | 13 secondes, 12 bases et l'historique |
| Échange réel, chronométré | à faire à l'arrivée de la carte de secours |
