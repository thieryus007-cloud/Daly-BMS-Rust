import { Icone } from '../../composants/Icone';
import { Paires } from '../../composants/Listes';
import { Pourquoi } from '../../composants/Pourquoi';
import { usePoints } from '../../crochets';
import { Courbe } from '../../dessins/Courbe';
import { duree, nombre, pourcent, puissance } from '../../format';
import { Lien } from '../../routes';
import type { Objet } from '../../types';
import { Automatismes, Passe } from './Communs';
import { useMesures } from './Depart';
import { Consommation } from './Prise';
import { CourbePiece } from './Temperature';
import { ecrire, nommer } from './valeurs';

/** « Pile » et mesures d'un capteur, dans cet ordre, s'il les a. */
function Mesures({ o, cles }: { o: Objet; cles: string[] }) {
  const l = cles.flatMap((c) => o.points.find((p) => p.cle === c) ?? []), lire = usePoints(o.id, l.map((p) => p.cle));
  return l.length ? <Paires liste={l.map((p) => [nommer(p), ecrire(p, lire(p.cle)?.v)] as const)} /> : null;
}
const passages = (ms: number, fois: number) => (fois ? `${fois} passage${fois > 1 ? 's' : ''}, ${duree(ms)} de présence en tout.` : 'Aucun passage sur cette période.');
const mouvements = (_: number, fois: number) => (fois ? `${fois} mouvement${fois > 1 ? 's' : ''}.` : 'Aucun mouvement sur cette période.');

export const Presence = ({ o }: { o: Objet }) => <>{o.id.startsWith('radar:') && <Lien className="btn" vers={`/presence/${o.id.slice(6)}`}><Icone nom="radar" />Voir le plan en direct</Lien>}<Mesures o={o} cles={['people', 'illuminance_lx', 'battery_pct', 'battery_low']} /><Passe point={`${o.id}/occupied`} dire={passages} lueur="var(--m-solaire)" /><Automatismes objet={o.id} /></>;
export const Mouvement = ({ o }: { o: Objet }) => <><Passe point={`${o.id}/motion`} dire={mouvements} lueur="var(--m-solaire)" /><Mesures o={o} cles={['battery_pct', 'battery_low']} /><Automatismes objet={o.id} /></>;
export const Bouton = ({ o }: { o: Objet }) => <><Mesures o={o} cles={['battery_pct', 'battery_low']} /><Automatismes objet={o.id} /></>;
export function Climat({ o }: { o: Objet }) {
  const a = (c: string) => o.points.some((p) => p.cle === c);
  return <><Mesures o={o} cles={['temperature_c', 'humidity_pct', 'pressure_hpa', 'battery_pct']} />{a('temperature_c') && <CourbePiece point={`${o.id}/temperature_c`} humidite={a('humidity_pct') ? `${o.id}/humidity_pct` : undefined} />}<Automatismes objet={o.id} /></>;
}

const ONGLETS: Record<string, [texte: string, vers: string]> = { batterie: ['Batteries', '/energie/batteries'], solaire: ['Solaire', '/energie/solaire'], energie: ['Énergie', '/energie'] };
/** Ce qu'on vient lire d'abord ; le reste est dans les détails techniques. */
const PREMIERS = ['soc_pct', 'power_w', 'pv_w', 'maison_w', 'solaire_w', 'irradiance_wm2', 'source', 'mode', 'energie_jour_kwh', 'rendement_jour_kwh', 'voltage_v', 'current_a', 'frequence_hz', 'temp_max_c', 'soh_pct', 'cycles'], MESURES = 8;
const pct = (v: number) => `${v} %`, watts = (v: number) => (Math.abs(v) >= 1000 ? `${nombre(v / 1000, 1)} kW` : `${nombre(v)} W`);
/** Batterie, solaire, énergie, et tout genre sans feuille propre : ses mesures, leur courbe, l'écran où elles prennent leur sens. */
export function Mesure({ o }: { o: Objet }) {
  const l = PREMIERS.flatMap((c) => o.points.find((p) => p.cle === c) ?? []), courbe = ['soc_pct', 'power_w', 'pv_w', 'maison_w', 'irradiance_wm2'].map((c) => l.find((p) => p.cle === c && p.historique)).find((p) => p !== undefined), vers = ONGLETS[o.genre];
  const mesures = useMesures(o.id);
  return (
    <>
      {courbe?.cle === 'power_w' && o.genre !== 'batterie' && o.genre !== 'solaire' ? <Consommation o={o} plus={mesures} /> : <><Mesures o={o} cles={(l.length ? l : o.points).filter((p) => !(mesures.length && /^(voltage_v|current_a|frequence_hz)$/.test(p.cle))).slice(0, MESURES).map((p) => p.cle)} />{mesures.length > 0 && <Paires liste={mesures} />}</>}
      {courbe && !(courbe.cle === 'power_w' && o.genre !== 'batterie' && o.genre !== 'solaire') && <section><div className="titre"><h2>{nommer(courbe)}, 24 h</h2></div><Courbe points={[{ point: `${o.id}/${courbe.cle}`, nom: nommer(courbe), couleur: o.genre === 'solaire' ? '--m-solaire' : o.genre === 'batterie' ? '--m-batterie' : '--m-maison' }]} heures={24} libelle={`${nommer(courbe)}, ${o.court}`} libre={courbe.unite === '%'} format={courbe.unite === '%' ? pourcent : courbe.unite === 'W' ? puissance : (v) => ecrire(courbe, v)} axeY={courbe.unite === '%' ? pct : courbe.unite === 'W' ? watts : undefined} /></section>}
      {o.id === 'deye:relais' && <Pourquoi o={o} />}
      {vers && <Lien className="lien" vers={vers[1]}>Écran {vers[0]}<Icone nom="chevron-right" /></Lien>}
      <Automatismes objet={o.id} />
    </>
  );
}
