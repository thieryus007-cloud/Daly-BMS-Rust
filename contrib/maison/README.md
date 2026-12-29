# santuario-maison

Tableaux de bord de la maison : un service qui réunit ce que `daly-bms-server`, `home-rules` et
`energy-manager` publient déjà, et l'interface qui l'affiche. Port 8100 ; 8443 en HTTPS, pour les téléphones.

- Plan et avancement : [docs/PLAN-dashboards-maison.md](../../docs/PLAN-dashboards-maison.md)
- Architecture, contrat, construction, installation, retour arrière :
  [docs/dashboards/01-architecture.md](../../docs/dashboards/01-architecture.md)
- Banc d'essai et recette : [docs/dashboards/07-recette.md](../../docs/dashboards/07-recette.md)

```bash
CARGO_TARGET_DIR=C:/t/maison cargo test
CARGO_TARGET_DIR=C:/t/maison cargo run -- --config config.dev.toml   # la vraie maison, en lecture seule
cd ui && npm ci && npm run build
```

Les commandes vers les appareils sont coupées tant que `[commandes] actives` est faux.
