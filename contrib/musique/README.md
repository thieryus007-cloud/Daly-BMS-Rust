# santuario-musique

Bibliothèque musicale de la maison (`docs/PLAN-musique.md`, phase M1). Lit des dossiers de
musique et les titres YouTube Music de la file de l'enceinte Sonos, et les réunit dans une base
SQLite. Les fichiers ne sont jamais modifiés et l'enceinte n'est jamais commandée.

- Étiquettes et pochettes ; volume intégré (LUFS, EBU R128) et pic vrai de chaque fichier.
- Doublons reconnus au son décodé, même si le nom ou les étiquettes diffèrent.
- Dossier injoignable : ses titres restent en base, marqués indisponibles.

```
cargo test
cargo build --release
santuario-musique --config config.toml     # page : http://127.0.0.1:8097/
```

| API (`/api/v1/musique/…`) | Rôle |
|---|---|
| `GET etat` | Titres par source, analyse restante, dossiers injoignables |
| `GET titres?q=&source=&liste=&album=&doublons=true&limite=&decalage=` | Recherche (préfixes, sans accents) |
| `GET titres/{id}/pochette`, `GET albums`, `GET listes`, `GET doublons` | Navigation |
| `POST passage` | Relire les dossiers |
| `POST listes/import-sonos` `{"nom": "…"}` | Enregistrer la file YouTube Music de l'enceinte comme liste |

Les `POST` exigent l'en-tête `X-Santuario: 1`. Importer une liste : la lancer dans l'application
Sonos, puis appeler `import-sonos` ; un import du même nom remplace la liste.
