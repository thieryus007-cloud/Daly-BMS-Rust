# Changement de boîtier du Pi5 : vers l'IPCBOX-CM5-A

Le « Pi5 » est un Compute Module 5 (CM5) avec mémoire eMMC. On déplace **le même module** de sa carte IO
actuelle vers un boîtier Waveshare IPCBOX-CM5-A, et on y met l'ancien NVMe de 256 Go.

| | |
|---|---|
| État | **en service dans le nouveau boîtier depuis le 29/12/2026** : câble réseau, deux bus RS485, NVMe ; reste le relevé du 30/12 (24 h sans délai dépassé sur les bus) |
| Durée sans Pi5 | environ 1 h 30, dont 30 à 45 min de montage |
| Réinstallation | **aucune** : le système est dans l'eMMC, soudée au module, et suit le module |
| Port USB du PC | seulement en secours, pour remettre l'image si le système ne démarre plus (§ 8) |

---

## 1. Ce qui change

| Sujet | Carte IO + HAT RS485 CAN (B) | IPCBOX-CM5-A |
|---|---|---|
| Bus ATS / ET112 / irradiance | RS485_0, `/dev/ttySC0` | **CH0**, `/dev/ttyAMA2` |
| Chaîne des cartes DL-WNT (3 BMS) | RS485_1, `/dev/ttySC1` | **CH1**, `/dev/ttyAMA3` |
| RS485 libres | aucun | CH2 `/dev/ttyAMA4`, CH3 `/dev/ttyAMA0` |
| Puces RS485 | SC16IS752 sur SPI1 | UART du CM5, isolés |
| CAN | `can0`, SPI0, GPIO 25 | `can0`, **SPI1, GPIO 17**, isolé. **Un seul port CAN** ; rien n'y est câblé aujourd'hui |
| NVMe | muet : `1000110000.pcie: link down` | **vu**, M.2 M, 2230 ou 2242 seulement |
| Ethernet | 1 port | ETH0 (1 Gbit/s, celui du CM5) et ETH1 (2,5 Gbit/s) |
| Alimentation | USB-C | bornier 7 à 36 V, bloc 12 V 4 A fourni |
| Retour en mode USB | cavalier J2 | bouton **BOOT** |
| Boîtier | — | **aluminium** : l'antenne interne du CM5 y passe mal (§ 5) |

Les anciens réglages du HAT ne doivent pas rester : SPI0 prendrait les broches de CH1 (GPIO 8 et 9) et du
ronfleur (GPIO 7), et GPIO 24 et 25 servent à une entrée et à un voyant. Vérifié hors ligne sur le noyau en
service (`dtmerge`) : les quatre RS485 et le CAN s'activent ensemble, sans conflit ; la console du système
reste sur `ttyAMA10`, hors des ports RS485.

L'ancien NVMe est un Kingston Design-In `OM3PDP3…-AD`. Kingston donne cette série en **2230** pour le modèle
voisin `…-A01`. À confirmer à la règle : 22 × 30 mm. En 22 × 80 mm, il n'entre pas.

---

## 2. À réunir avant de commencer

- IPCBOX-CM5-A et son sachet : vis, entretoises noires, bande thermique rose, borniers, bloc 12 V.
- L'ancien NVMe de 256 Go ; le câble Ethernet actuel, assez long pour le nouvel emplacement.
- La clé Bluetooth UB500 ; une petite rallonge USB si le boîtier va dans une armoire.
- Un câble USB-C **de données** vers ce PC, pour le secours.
- Quatre étiquettes : `CH0 A`, `CH0 B`, `CH1 A`, `CH1 B`.
- Facultatif : kit d'antenne pour CM5 (prise U.FL) ; pile d'horloge à fiche 2 points, pour le connecteur RTC. Sans
  pile, l'heure repart d'une date ancienne après chaque coupure de courant ; `boitier-cm5.sh demarrage` y remédie (§ 6).

**Prendre une photo** du HAT, fils et cavaliers en place, avant de débrancher.

---

## 3. Pendant l'arrêt

| | Pi5 éteint |
|---|---|
| Batteries et solaire | continuent : le GX passe seul à une limite de charge de 90 A en 35 s (mesuré, `PLAN-dvcc-bms-agrege.md`) |
| GX | alarme « Internal failure » après 90 s : normale, elle disparaît au retour |
| Relais DEYE, climatiseurs, chauffe-eau | restent dans leur dernier état : personne ne les pilote |
| Arrêtés | automatismes, commandes Matter et molettes, musique, alertes Telegram, tableaux de bord, caméras, garage par MQTT |

**Bon moment** : le matin, batterie sous 90 %, chauffe-eau et climatiseurs dans un état acceptable pour deux heures.

---

## 4. Arrêt et sauvegarde finale (par Claude, depuis le PC)

Une sauvegarde complète des fichiers est déjà sur le PC (`C:\Users\thier\sauvegarde-pi5\`). Le jour du changement :

1. Noter l'état : `boitier-cm5.sh verifier`, PID, SOC, position du chauffe-eau et du relais DEYE.
2. Installer `nvme-cli` tant qu'il y a Internet (contrôle du disque, § 7).
3. Arrêter dans l'ordre : `home-rules`, `santuario-*`, `matter-gateway`, `ble-gateway`, `energy-manager`, puis `daly-bms`.
   **Ne jamais tuer `daly-bms`** : attendre la fin de son arrêt, sinon sa base repart en récupération.
4. Image complète de l'eMMC vers le PC, une fois les services arrêtés :

   ```bash
   ssh pi5compute@192.168.1.141 'sudo fstrim /; sync; sudo dd if=/dev/mmcblk0 bs=4M status=none | zstd -T4 -3 -q' > emmc.img.zst
   zstd -tq emmc.img.zst && sha256sum emmc.img.zst
   ```

   **Ne pas éteindre si ce contrôle échoue.** Prévoir 15 Go libres sur le PC.
5. Écrire les réglages du nouveau boîtier, puis éteindre :

   ```bash
   sudo boitier-cm5.sh ipcbox --essai     # montre les changements
   sudo boitier-cm5.sh ipcbox             # les écrit, avec sauvegardes
   sudo poweroff
   ```

   Deux fichiers changent : `config.txt` (ports) et `/etc/daly-bms/config.toml` (noms des deux ports).

---

## 5. Montage et câblage (par l'utilisateur)

Attendre que le voyant vert ACT reste éteint 10 s, **puis** couper l'alimentation. Toucher un objet métallique relié à la
terre avant de prendre le module. [Guide illustré du fabricant](https://docs.waveshare.com/IPCBOX-CM5-A-Assembly-Guide).

**A. Module, hors du boîtier**

1. Débrancher les fils du HAT en les étiquetant. Retirer le HAT, puis le CM5, en tirant droit des deux côtés.
   Retirer son radiateur s'il en porte un : le boîtier sert de radiateur.
2. Poser les 4 entretoises noires, puis le CM5 sur la carte IPCBOX, prises alignées, en appuyant jusqu'au clic des deux côtés.
3. **Ne pas mettre le NVMe tout de suite.**
4. Relier **ETH0** au réseau, puis le bloc 12 V au bornier vert : **+ sur VIN, − sur GND**. Vérifier la polarité deux fois.
   Ne pas alimenter en même temps par l'USB-C. Appuyer sur PWR si rien ne s'allume.

   → *Claude contrôle le premier démarrage par le câble (`192.168.1.142`). Attendu : réponse en moins de 2 min,
   `/dev/ttyAMA2` et `/dev/ttyAMA3` présents, `can0` présent ; les bus sans données, puisque rien n'est câblé.*
5. Claude éteint proprement. Couper le 12 V, mettre le NVMe dans l'emplacement **M.2 M**, côté CM5, vis sur le plot
   **2230**. Remettre le 12 V.

   → *Claude regarde si le disque est vu, sans le monter. Attendu : disque vu, car les deux disques essayés étaient muets
   dans l'ancien boîtier. S'il reste muet, le disque est en cause et il en faudra un neuf, en 2230 ou 2242.*

**B. Fermeture** : éteindre, couper le 12 V, poser la bande rose sur les puces, visser la carte dans le boîtier, fermer.

**C. Cavaliers jaunes 120 Ω** : en place sur **CH0 et CH1**, comme sur le HAT ; retirés sur CH2, CH3 et CAN. À régler
avant de fermer.

**D. Fils**, alimentation coupée. CH0 et CH1 sont sur la rangée du **bas**, CH2 et CH3 sur celle du haut.

| Fil actuel | Va sur |
|---|---|
| RS485_0 **A** (ATS, ET112, irradiance) | **R/A0** |
| RS485_0 **B** | **T/B0** |
| RS485_0 **G** | **GND** voisin de T/B0 |
| RS485_1 **A** (carte DL-WNT 1, paire orange) | **R/A1** |
| RS485_1 **B** | **T/B1** |
| RS485_1 **G** | **GND** voisin de T/B1 |

Clé Bluetooth : dans une prise USB 2.0. Rien sur CAN, IN, OUT, CH2 et CH3.

Les voyants, le ronfleur et les entrées ne servent à rien dans cette installation.

---

## 6. Remise en service (par Claude)

1. `boitier-cm5.sh verifier` : ports, `can0`, clé Bluetooth sur `hci1`, réseau, services, 3 compteurs ET112, 3 BMS.
2. **Réseau.** Les appareils, les écrans et le certificat connaissent `192.168.1.141`, portée aujourd'hui par le Wi-Fi.
   Dans un boîtier en aluminium, la mettre sur le câble :

   ```bash
   sudo boitier-cm5.sh cable     # .141 sur ETH0, .142 sur le Wi-Fi ; « wifi » pour l'inverse
   ```

   Le câble transporte déjà les routes Thread et IPv6. Sans câble au nouvel emplacement : antenne externe sur la prise
   U.FL, `dtparam=ant2` dans `config.txt`, et un signal meilleur que −65 dBm (−42 dBm dans l'ancien boîtier).
3. **Ordre de démarrage**, installé par `sudo boitier-cm5.sh demarrage` (retour : `--annuler`) :
   - `home-rules`, `energy-manager`, `santuario-planificateur`, `santuario-collecteur` et `santuario-musique` attendent
     l'heure du réseau, 90 s au plus. `daly-bms` n'attend pas : il parle au GX ;
   - la clé Bluetooth est chargée après la radio interne, donc toujours en `hci1`, le nom que connaît `matter-gateway`.
4. Maison : GX (3 packs, alarme disparue), une lampe Matter, un relais Bluetooth, une caméra, une décision de `home-rules`.

| Symptôme | Cause à chercher d'abord |
|---|---|
| Un bus muet, l'autre bon | fils du bus muet : bon canal, borne serrée |
| Octets illisibles `e5 xx e5 xx … ff ff` | A et B inversés sur ce canal |
| Les deux bus échangés | CH0 et CH1 permutés |
| `ttyAMA2` absent | `config.txt` : bloc `boitier` manquant |
| `can0` absent | `config.txt` : `spi1-1cs` avant `mcp2515`, `interrupt=17` |
| Clé Bluetooth sur `hci0` | `systemctl status bluetooth-ordre`, puis redémarrer le Pi5 |
| Météo ou LG ThinQ « muets » depuis des jours après une coupure | heure fausse au démarrage : `chronyc tracking`, `systemctl status chrony-wait`, puis `sudo systemctl restart energy-manager` |

**Fini quand** `verifier` répond « Tout est conforme », y compris après un second redémarrage, et que 24 h passent
sans délai dépassé sur les deux bus.

---

## 7. Le NVMe de 256 Go

Relu en entier le 29/12 : 256 Go sans une erreur, usure 3 %. Jamais formaté. Il porte :

| Quoi | Où | Sans NVMe |
|---|---|---|
| Historique des mesures et de Matter | `/mnt/nvme/daly-bms/` | `daly-bms` démarre et pilote, sans historique |
| Musique et conversions | `/mnt/nvme/musique`, `/mnt/nvme/santuario-musique` | titres indisponibles, annonces possibles |
| Grafana | `/mnt/nvme/grafana/{data,log,plugins}` | Grafana arrêté |
| Compilation | `/mnt/nvme/pi5-home/emmc-rust` (lien `~/emmc-rust`) | pas de compilation |
| Journal du système | `/mnt/nvme/journal`, monté sur `/var/log/journal` | journal sur l'eMMC |

Sur l'eMMC restent le système, les configurations, les règles, les alarmes (`alerts.db`) et la base de la musique : la
maison fonctionne sans le NVMe.

- **Deux historiques** : `metrics.redb` (depuis le 22/12/2026, en service) et `metrics-jusqu-au-20261220.redb`, l'ancien,
  gardé tel quel ; copie vérifiée sur le PC. Ses totaux par jour sont dans l'écran Énergie (`dashboards/02-donnees.md`
  § 7 bis) ; ses courbes détaillées ne sont pas affichées.
- **S'il disparaît** : la page Monitoring et l'écran Système l'affichent « absent » ; `dmesg | grep -i nvme`, puis
  `diagnostic-depannage.md` § 10.8.

---

## 8. Retour en arrière

**Le système démarre, mais on revient à l'ancien boîtier** : `sudo boitier-cm5.sh hat`, éteindre, remettre le CM5 sur
l'ancienne carte et les fils sur le HAT. Garder l'ancien montage intact jusqu'à la fin du § 6.

**Le système ne démarre pas** : réinstaller depuis ce PC, par USB.

1. Couper le 12 V et tout débrancher. Maintenir **BOOT**, relier l'USB-C du boîtier au PC, relâcher quand le voyant s'allume.
   Le PC l'alimente ; un autre appareil branché peut empêcher la détection.
2. Dans **PowerShell** :

   ```powershell
   $rb = 'C:\Program Files (x86)\Raspberry Pi'
   & "$rb\rpiboot.exe" -d "$rb\mass-storage-gadget64"
   ```

   L'eMMC apparaît comme un disque. Une console `root` s'ouvre aussi sur un port série : elle suffit souvent à corriger un
   fichier sans rien effacer (`diagnostic-depannage.md` § 10.8).
3. **En dernier recours, car tout est effacé** : Raspberry Pi Imager, « Utiliser une image personnalisée », `emmc.img.zst`,
   disque `mmcblk0`. Vérifier deux fois le disque choisi.

---

## 9. À mettre à jour ensuite

`integration-materiel.md` § 1, `TRANSITION-architecture-rs485-wnt.md` § 0, `diagnostic-depannage.md` § 10.8 (bouton BOOT au
lieu de J2), et ce document : état et date.

Sources : [IPCBOX-CM5-A](https://docs.waveshare.com/IPCBOX-CM5-A),
[RS485](https://docs.waveshare.com/IPCBOX-CM5-A-Tutorials-RS485-RS232),
[CAN](https://docs.waveshare.com/IPCBOX-CM5-A-Tutorials-CAN),
[NVMe](https://docs.waveshare.com/IPCBOX-CM5-A-Tutorials-NVMe),
[Kingston Design-In](https://media.kingston.com/pdfs/emmc/MKF_941-Design-in-SSD_us.pdf).
