import { Carte } from '../composants/Carte';
import { Entete } from '../composants/Entete';
import { Icone } from '../composants/Icone';
import { Segments } from '../composants/Segments';
import { direct, useLien } from '../crochets';
import { ECRANS, Lien, pageExistante } from '../routes';
import { choisirTheme, useTheme } from '../theme';

/** Pages actuelles : elles restent la référence pour configurer et diagnostiquer. */
export const PAGES: [groupe: string, pages: [nom: string, adresse: string][]][] = [
  ['Énergie', [
    ['Fiche d’un BMS', ':8080/dashboard/bms/1'], ['Commutateur', ':8080/dashboard/ats'], ['Synoptique', ':8080/dashboard/visualization'], ['Énergie prévue', ':8092/#/energie'],
  ]],
  ['Maison', [
    ['Climatisation Toshiba', ':8080/dashboard/toshiba'], ['Automatismes', ':8092/#/automatismes'], ['Appareils', ':8092/#/appareils'], ['Lieux', ':8092/#/appareils/lieux'],
    ['Registre', ':8092/#/appareils/registre'], ['Musique', ':8092/musique/'],
  ]],
  ['Diagnostic', [
    ['Règles d’alerte', ':8080/dashboard/alerts'], ['Indicateurs d’alarmes', ':8080/dashboard/alerts#indicateurs'], ['Journal des alarmes', ':8080/dashboard/alerts#journal'], ['Moniteur', ':8080/dashboard/monitor'], ['Matter', ':8080/dashboard/matter'], ['Bluetooth', ':8080/dashboard/ble'], ['Journal', ':8092/#/journal'],
    ['Changements', ':8092/#/changements'], ['Console', ':8080/dashboard/console'], ['Journaux', ':8080/dashboard/logs'], ['Réglages', ':8080/dashboard/settings'], ['Grafana', ':3000'],
  ]],
];
const DEUX = { gridTemplateColumns: 'minmax(0, 1fr) auto' };
const THEMES = [['auto', 'Automatique'], ['clair', 'Clair'], ['sombre', 'Sombre']] as const;

export default function Plus() {
  const theme = useTheme(), lien = useLien();
  // Les écrans déjà dans la barre du bas n'ont pas besoin d'être répétés ici.
  const ecrans = ECRANS.filter((e) => (e.rail || e.plus) && !e.barre);
  return (
    <>
      <Entete titre="Plus" />
      <div className="grille">
        <div className="g-4 pile">
          {ecrans.length > 0 && (
            <Carte titre="Écrans">
              <div className="liste">{ecrans.map((e) => <Lien key={e.chemin} className="rang" vers={e.chemin}><Icone nom={e.icone} /><span className="fort">{e.titre}</span><Icone nom="chevron-right" /></Lien>)}</div>
            </Carte>
          )}
          <Carte titre="Cet écran">
            <div className="col" style={{ gap: 14 }}>
              <Segments libelle="Thème" valeurs={THEMES} actif={theme} surChoix={choisirTheme} />
              <span className="petit att">Automatique suit cet appareil. Le bouton Sombre ou Clair est sur chaque page.</span>
              <Lien className="btn" vers="/plus?favoris=liste"><Icone nom="star" />Favoris</Lien>
              <button className="btn" onClick={() => location.reload()}><Icone nom="refresh-cw" />Recharger</button>
            </div>
          </Carte>
          <Carte titre="À propos">
            <div className="liste">
              {[['Liaison', lien === 'direct' ? 'directe' : lien === 'coupe' ? 'coupée' : 'en cours'], ['Version', direct.version ?? '—'], ['Service', location.host]].map(([nom, v]) => (
                <div key={nom} className="rang court" style={DEUX}><span className="att">{nom}</span><span className="tab">{v}</span></div>
              ))}
            </div>
          </Carte>
        </div>
        <div className="g-8 pile">
          <Carte titre="Pages existantes">
            <div className="mesures" style={{ alignItems: 'start' }}>
              {PAGES.map(([groupe, pages]) => (
                <div key={groupe}>
                  <div className="petit att fort">{groupe}</div>
                  <div className="liste">
                    {pages.map(([nom, a]) => <a key={a} className="rang" href={pageExistante(a)} style={DEUX}><span>{nom}</span><Icone nom="external-link" /></a>)}
                  </div>
                </div>
              ))}
            </div>
          </Carte>
        </div>
      </div>
    </>
  );
}
