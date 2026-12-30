# santuario-radars

Relais des radars de présence de la maison : HLK-LD6001A et HLK-LD6001B, chacun derrière une carte XIAO ESP32-S3.
Il lit les pages que ces cartes servent déjà, donc **aucun micrologiciel n'est changé**, et il donne le même document
pour les deux modèles. santuario-maison l'affiche (écran Présence, `docs/dashboards/ecrans/15-presence.md`) et
home-rules en fait un capteur de présence comme les autres.

## Ce qu'il fait

- **Une demande par seconde et par radar**, sur une seule connexion : la carte n'a que peu de connexions à donner. Les
  écrans ouverts lisent le relais, jamais la carte.
- **Le modèle est reconnu seul**, d'après les noms des réglages. Un radar s'ajoute donc par sa seule adresse IP.
- **Les positions sont rendues dans le repère de la pièce** (coin en haut à gauche, mètres, hauteur au-dessus du sol),
  pour une pose au plafond ou au mur. Une cible à plus de 30 cm derrière un mur est montrée, jamais comptée.
- **Un silence n'est jamais une absence.**
  - Sans réponse depuis 20 s : `muet`. La carte répond mais la mesure est arrêtée depuis 30 s : `fige`.
  - Dans les deux cas la présence est inconnue (`null`), et le capteur devient indisponible sur MQTT.
- **La présence est vraie aussitôt**, et fausse après le délai du radar (30 s par défaut). Le nombre de personnes est
  stabilisé sur 15 s.
- **Une carte des positions** est tenue par carrés de 25 cm et par heure, pendant 30 jours.

## Sorties

| Sortie | Contenu |
|---|---|
| `GET /api/v1/radars` (127.0.0.1:8102) | tous les radars : état, présence, personnes, cibles, pièce, zones, santé |
| `GET /api/v1/radars/{id}/points`, `…/carte?heures=`, `…/reglages` | nuage de points, temps passé par endroit, réglages avec leurs bornes |
| `POST /api/v1/radars`, `…/essai`, `PUT` et `DELETE /api/v1/radars/{id}` | ajouter, essayer sans garder, changer, retirer |
| `PUT /api/v1/radars/{id}/reglages`, `…/zones`, `…/piece`, `POST …/redemarrer` | écritures dans la carte, une par geste |
| `santuario/radar/<id>/state` (retenu) | `{"name", "model", "available", "values": {"occupied", "people", "rssi"}, "updated_at"}`, au changement et toutes les minutes ; vide au retrait |

- L'API n'écoute que sur 127.0.0.1 ; santuario-maison est son seul client. L'adresse d'un radar n'est rendue que dans
  ses réglages.
- Une adresse hors des réseaux privés est refusée.
- Une valeur hors bornes est refusée avant l'envoi. La carte ignore en silence ce qui ne lui plaît pas : le relais
  compare sa réponse à la demande, et dit si elle n'a pas suivi.
- Un ajout, un retrait, un nom, une pièce, un délai ou le sens du plan n'écrivent rien dans la carte.

## Pages lues sur les cartes

| Page | HLK-LD6001A | HLK-LD6001B |
|---|---|---|
| `/hlk_targets.json` | `targets` avec identifiant et vitesse | `debug2Targets`, plus fine ; `targets` à défaut |
| `/radar_settings` | portée, seuils au loin et de près, hauteurs, signe de vie, une zone **surveillée** | portée, sensibilité, intervalles, signe de vie, six zones **ignorées** |
| `/room_config` | dimensions, pose, hauteur du radar, distance du mur | idem |
| `/radar_restart` | relance de la mesure | idem |

Les deux modèles ont leurs propres noms, bornes et zones : `src/modele.rs` est le seul endroit qui les connaît.
Un corps de demande dépasse vite ce que la carte lit (255 octets pour la 6001B) : les zones partent une par une.

## Compiler, essayer, installer

- `cargo test` : fausses cartes des deux modèles, bâties sur des réponses réelles (`essais/`), et le vrai relais.
- `scripts/maison-bench/essais/presence.mjs` : le relais, l'application et le navigateur ensemble.
- `node scripts/maison-bench/radars.mjs` : deux fausses cartes et le relais sur 8102, pour développer.
- Première installation :

```sh
sudo install -m 644 santuario-radars.sysusers /usr/lib/sysusers.d/santuario-radars.conf && sudo systemd-sysusers
sudo install -d -m 755 /etc/santuario-radars
printf '# Differences avec contrib/radars/config.example.toml\n' | sudo tee /etc/santuario-radars/config.toml
sudo install -m 755 target/release/santuario-radars /usr/local/bin/santuario-radars
sudo install -m 644 santuario-radars.service /etc/systemd/system/ && sudo systemctl daemon-reload
sudo systemctl enable --now santuario-radars
```

- Versions suivantes : `scripts/installer-binaire-pi5.sh santuario-radars <commit> <suffixe>`.
