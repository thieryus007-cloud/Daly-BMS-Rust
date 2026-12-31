import { useMemo, useState } from 'react';
import { Icone } from '../../composants/Icone';
import { Interrupteur } from '../../composants/Interrupteur';
import { Paires } from '../../composants/Listes';
import { Pourquoi } from '../../composants/Pourquoi';
import { Segments } from '../../composants/Segments';
import { useBascule } from '../../composants/Tuile';
import { useActives, useCommande, useMaintenant, usePoints, useSujet } from '../../crochets';
import { cleJour } from '../../dates';
import { Barres } from '../../dessins/BarresJour';
import { Courbe } from '../../dessins/Courbe';
import { duree, energie, heure, minuit, nombre, puissance } from '../../format';
import { useJours } from '../../lecture';
import { permis } from '../../presenter';
import type { Objet } from '../../types';
import { valeur } from '../energie/calculs';
import { Automatismes, Echec, Partie } from './Communs';
import { Depart, relaisDe, useMesures } from './Depart';
import { Empeche } from './Lampe';
import { ecrire } from './valeurs';

const watts = (v: number) => (v >= 1000 ? `${nombre(v / 1000, v % 1000 ? 1 : 0)} kW` : `${nombre(v, v % 1 ? 1 : 0)} W`);
/** Énergie du jour d'un appareil dans les agrégats du service ; `null` : il n'y est pas. */
export const cleEnergie = (o: Objet): string | null => (o.id === 'lg:chauffe-eau' ? 'eau_kwh' : o.id === 'toshiba:budget' ? 'clim_kwh' : /^matter:/.test(o.id) && o.genre === 'prise' ? `obj:${o.id}_kwh` : null);
const couleurDe = (o: Objet) => (o.id === 'lg:chauffe-eau' ? '--m-eau' : o.id === 'toshiba:budget' ? '--m-clim' : ['matter:8', 'matter:25'].includes(o.id) ? '--m-froid' : ['matter:3', 'matter:21', 'matter:32'].includes(o.id) ? '--m-electro' : '--m-autres');

/** Puissance maintenant, énergie d'aujourd'hui et d'hier, courbe de 24 h ou barres de 7 jours. */
const PERIODES = [['jour', '24 h'], ['semaine', '7 jours']] as const;
export function Consommation({ o, plus = [] }: { o: Objet; plus?: (readonly [string, string])[] }) {
  const lire = usePoints(o.id, ['power_w', 'energie_jour_kwh']), minute = useMaintenant(60000), auj = cleJour(minute), cle = cleEnergie(o), [periode, setPeriode] = useState<'jour' | 'semaine'>('jour');
  const cles = useMemo(() => Array.from({ length: 8 }, (_, i) => cleJour(minuit(minute, i - 7))), [auj]), lu = useJours(cles[0], auj), jours = useMemo(() => cles.map((c) => lu.donnees?.jours.find((j) => j.jour === c && cle !== null && valeur(j, cle) !== null)), [lu.donnees, cles, cle]);
  const w = lire('power_w'), propre = lire('energie_jour_kwh')?.v, n = (v: unknown) => (typeof v === 'number' ? v : null), points = useMemo(() => [{ point: `${o.id}/power_w`, nom: 'Puissance', couleur: couleurDe(o), aire: true }], [o.id]);
  const du = (i: number) => (cle && jours[i] ? valeur(jours[i], cle) : null), liste = [cle || propre !== undefined ? (['Aujourd’hui', energie(cle ? du(7) : n(propre))] as const) : null, cle ? (['Hier', energie(du(6))] as const) : null, ...plus];
  return (
    <>
      <div className="col" style={{ gap: 6 }}><div className="ligne" style={{ alignItems: 'baseline' }}><span className="grand tab">{puissance(w?.d ? n(w.v) : null)}</span><span className="att">maintenant</span></div><Paires liste={liste} /></div>
      <section>
        <div className="titre"><h2>Historique</h2>{cle && <Segments classe="pousse" libelle="Période" valeurs={PERIODES} actif={periode} surChoix={setPeriode} />}</div>
        {periode === 'jour' ? <Courbe points={points} heures={24} libelle={`Puissance, ${o.court}`} format={puissance} axeY={watts} /> : <Barres cles={cles} jours={jours} aujourdhui={auj} cle={cle!} couleur={couleurDe(o)} mini={0.5} format={energie} libelle={`Énergie par jour, ${o.court}`} />}
      </section>
    </>
  );
}

export function Prise({ o, joignable }: { o: Objet; joignable: boolean }) {
  const lire = usePoints(o.id, ['on', 'relais', 'canal1_relais', 'canal2_relais', 'power_w', 'current_a', 'voltage_v']), actives = useActives(), w = lire('power_w')?.v, [marche] = useCommande(o.id, 'on');
  const a = permis(o, lire, { actives, marche, niveau: { etape: 'repos' } }), { basculer, fenetre } = useBascule(o, typeof w === 'number' ? w : null), tableau = !o.points.some((p) => p.cle === 'on'), relais = relaisDe(o), mesures = useMesures(o.id);
  const def = (c: string) => o.points.find((p) => p.cle === c), plus = ['voltage_v', 'current_a', 'relais', 'canal1_relais', 'canal2_relais'].filter((c) => !relais.includes(c) && !(mesures.length && /_[av]$/.test(c))).flatMap((c) => { const d = def(c); return d ? [[c === 'voltage_v' ? 'Tension' : c === 'current_a' ? 'Courant' : c === 'relais' ? 'Disjoncteur' : `Voie ${c[5]}`, ecrire(d, lire(c)?.v)] as const] : []; });
  return (
    <>
      {o.protege ? <div className="note"><Icone nom="lock" />Reste toujours alimenté : se coupe à la prise elle-même.</div> : relais.length ? <Depart o={o} joignable={joignable} /> : tableau ? <div className="note"><Icone nom="info" />Se commande au tableau électrique.</div> : (
        <div className="col" style={{ gap: 14 }}>
          <div className="ligne"><span className="fort">Marche</span><span className="pousse"><Interrupteur marche={a ? a.marche : lire('on')?.v === true} libelle={o.court} desactive={!a || a.desactive} surChoix={basculer} /></span></div>
          <Echec objet={o.id} cles={['on']} /><Empeche joignable={joignable} actives={actives} />
        </div>
      )}
      {!tableau && !o.protege && <Pourquoi o={o} relire={lire('on')?.ts ?? 0} />}
      <Consommation o={o} plus={[...mesures, ...plus]} />
      {o.id === 'matter:3' && <Linge />}
      <Automatismes objet={o.id} />
      {fenetre}
    </>
  );
}

function Linge() {
  const ruban = useSujet('ruban'), plan = useSujet('plan'), maintenant = useMaintenant(60000), der = ruban?.blocs.filter((b) => b.usage === 'electro' && !b.prevu && b.noms.some((n) => /linge/i.test(n))).at(-1), prochain = plan?.lave_linge.find((c) => c.depart_ts > maintenant);
  if (!der && !prochain) return null;
  return <Partie titre="Le linge"><Paires liste={[der ? ['Dernier cycle', `${heure(der.debut_ts, maintenant)}, ${duree(der.fin_ts - der.debut_ts)}`] : null, prochain ? ['Meilleur départ', heure(prochain.depart_ts, maintenant)] : null]} /></Partie>;
}
