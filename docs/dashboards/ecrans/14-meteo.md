# Écran Météo

**Question** : quel temps fait-il, et que faut-il prévoir ?

| | |
|---|---|
| Route | `/meteo` ; entrée « Météo » du menu, et la température du dehors en haut de l'Accueil |
| Sujets | `meteo`, `plan`, `synthese` |
| Lot | 13 |
| Source | OpenWeatherMap, lu par le Pi5 seulement : aucune page ne parle à Internet |

---

## 1. Disposition

`h1` « Météo ». Phrase calculée par le service, sur les 24 h à venir :

| Condition | Phrase |
|---|---|
| il pleut, il neige | « Pluie jusque vers 18 h. », « Neige jusqu’à demain vers 2 h. » |
| une heure à 40 % de risque ou plus | « Pluie probable vers 18 h. » |
| sinon | « Pas de pluie prévue dans les 24 h. » |
| une heure à 0 °C ou moins | « Gel attendu demain vers 0 h, jusqu’à −1 °C. » (l'heure où il commence) |
| vent de 50 km/h ou plus | « Vent fort vers 21 h, 54 km/h. » |

| Carte | Largeur | Contenu |
|---|---|---|
| Alerte (une par alerte) | 12 | titre, émetteur, début et fin, texte. Formule complète seulement |
| Maintenant | 4 | ciel, température, ressenti ; vent et côté d'où il vient, rafales, humidité, point de rosée, pression, nuages, indice UV, visibilité, lever et coucher ; « OpenWeatherMap, il y a 4 min » |
| Heure par heure | 8 | 24 h en bande (heure, ciel, température, risque de pluie dès 10 %), puis une courbe de 48 h : Température, Pluie ou Vent |
| Jours à venir | 8 | ciel, texte, risque et quantité de pluie, **soleil attendu en kWh** (aujourd'hui : `synthese.energie.soleil_prevu_kwh`, le nombre de l'Accueil ; demain : sujet `plan`), minimum et maximum sur une échelle commune |

Une valeur que la formule ne donne pas n'a pas de ligne. Au-dessous de 1 200 px : une colonne, « Maintenant » d'abord.

---

## 2. Source

`src/meteo.rs`, configuration `[meteo]` du Pi5 :

| Clé | Valeur |
|---|---|
| `source` | `https://api.openweathermap.org` ; `""` coupe la météo |
| `cle` | **fichier** qui contient la clé (`/etc/santuario-maison/openweathermap.cle`, `root:santuario-maison`, 640). Jamais dans le dépôt, un journal ou une page |
| `latitude`, `longitude` | dans la configuration du Pi5 seulement ; envoyées arrondies au centième de degré (environ 1 km) |

- **Deux formules**, sans réglage : [One Call 3.0](https://openweathermap.org/api/one-call-3) (heures, 8 jours, alertes, UV,
  rosée ; abonnement à part, 1 000 appels par jour offerts) ; si la clé n'y a pas droit, `weather` et `forecast` 2.5, gratuits
  (pas de 3 h, 5 jours, ni UV ni alerte). La formule complète est réessayée une fois par jour.
- **Cadence** : 10 min, soit 144 appels par jour (288 avec la formule gratuite) ; 2 min après un échec, 1 h après « trop
  d'appels ».
- La clé est relue à chaque demande : la poser ou la changer ne demande pas de redémarrage (30 s au plus).
- Le planificateur et `energy-manager` gardent leur propre source (Open-Meteo) : cet écran ne commande rien.

| `etat` | À l'écran |
|---|---|
| `ok` | — |
| `attente` | « La météo n’a pas encore répondu. » |
| `sans_cle` | « La clé OpenWeatherMap n’est pas encore posée sur le Pi5. » |
| `sans_position` | « La position de la maison manque dans la configuration du Pi5. » |
| `cle_refusee` | « OpenWeatherMap refuse la clé. Une clé neuve met jusqu’à deux heures à marcher. » |
| `muette` | « OpenWeatherMap ne répond pas. » |

Une réponse de plus de 45 min est périmée : l'écran s'atténue et dit l'heure de la dernière réponse. Tout est une prévision ou
une estimation (`q = estimee`) ; la température **mesurée** du dehors reste celle de l'Accueil.

---

## 3. À vérifier

1. Sans clé : le message, et aucune demande vers OpenWeatherMap. Clé posée : la météo en 30 s, sans redémarrer.
2. Ni la clé ni la position dans le journal du service ou dans une réponse à une page.
3. Formule gratuite : pas de 3 h, aucune ligne vide. Clé refusée : le message.
4. Changement de jour : « Aujourd’hui » et « Demain » suivent l'heure de la maison.
5. 390 px : aucun débordement.
