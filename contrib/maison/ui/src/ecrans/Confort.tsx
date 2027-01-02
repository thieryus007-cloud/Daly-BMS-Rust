import { useMemo } from 'react';
import { Carte } from '../composants/Carte';
import { CarteClim } from '../composants/CarteClim';
import { CarteEau } from '../composants/CarteEau';
import { Conseils } from '../composants/ConseilCarte';
import { Entete } from '../composants/Entete';
import { Segments, useChoix } from '../composants/Segments';
import { Attente, Silhouette } from '../composants/Silhouette';
import { Puce } from '../composants/TuileVue';
import { useHistorique, useMaintenant, useSujet, useValeurs } from '../crochets';
import { Etincelle } from '../dessins/Etincelle';
import { ABSENT, nombre, pourcent, temperature } from '../format';
import type { Clim, Nombre, PiecePrevue, Registre, Synthese } from '../types';
import { etendue, humiditeEnMots, mesurees, nomUnite, phraseConfort, prevueEnMots, type Case } from './confort/calculs';
import { PlanChauffage } from './confort/PlanChauffage';
import { BudgetClim } from './pieces/Resumes';

/** `/confort` : fait-il bon, et pourquoi la maison chauffe-t-elle ainsi (docs/dashboards/ecrans/04-confort.md). */
export default function Confort() {
  const clim = useSujet('clim'), s = useSujet('synthese'), r = useSujet('registre');
  if (!clim || !s || !r) return <><Entete titre="Confort" phrase={<Attente />} /><Silhouette hauteur={420} /></>;
  const zone = (id: string | null) => r.zones.find((z) => z.id === id), etage = (id: string | null) => r.etages.find((e) => e.id === zone(id)?.etage);
  const unites = [...clim.unites].sort((a, b) => (etage(b.lieu)?.niveau ?? 0) - (etage(a.lieu)?.niveau ?? 0) || (zone(a.lieu)?.nom ?? '').localeCompare(zone(b.lieu)?.nom ?? '', 'fr')), eau = r.objets.find((o) => o.genre === 'eau');
  return (
    <>
      <Entete titre="Confort" phrase={phraseConfort(clim)} droite={<div className="dehors"><b className="tab">{temperature(s.dehors.temperature_c)}</b><div className="petit att tab">dehors{s.dehors.humidite_pct === null ? '' : ` · ${pourcent(s.dehors.humidite_pct)}`}</div></div>} />
      <div className="grille">
        {unites.map((u, i) => <CarteClim key={u.id} classe="g-4" objet={u.id} titre={zone(u.lieu)?.nom ?? nomUnite(u.id)} sous={[etage(u.lieu)?.nom, nomUnite(u.id)].filter(Boolean).join(' · ')} ordre={1 + i} />)}
        {eau && <CarteEau classe="g-6" ordre={5} sous={etage(eau.lieu)?.nom} />}
        <BudgetClim classe="g-6" ordre={6} complet />
        {clim.chauffage && <PlanChauffage plan={clim.chauffage} nom={(id) => zone(id)?.nom ?? id} ordre={7} />}
        <Mesures r={r} s={s} clim={clim} />
      </div>
    </>
  );
}

const VUES = [['0', 'Maintenant'], ['24', '24 h'], ['168', '7 j'], ['prevu', 'À venir']] as const;
function Mesures({ r, s, clim }: { r: Registre; s: Synthese; clim: Clim }) {
  const [vue, setVue] = useChoix('maison.mesures', VUES), ids = r.objets.filter((o) => o.genre === 'climat').flatMap((o) => [`${o.id}/temperature_c`, `${o.id}/humidity_pct`]), lire = useValeurs(ids), cases = mesurees(r, s, clim, lire);
  const prevu = vue === 'prevu', heures = prevu ? 0 : Number(vue), { donnees: d } = useHistorique(heures ? cases.map((c) => c.point).slice(0, 6) : [], heures || 24, 200), aerer = s.conseils.filter((c) => c.genre === 'aerer');
  return (
    <Carte classe="g-12" titre="Toutes les pièces mesurées" ordre={8} plus={<Segments classe="pousse" libelle="Ce que montrent les cases" valeurs={VUES} actif={vue} surChoix={setVue} />}>
      {prevu ? <Prevues cases={cases} clim={clim} /> : <div className="mesures">{cases.map((c) => <UneCase key={c.cle} c={c} courbe={heures && d ? ((d.series.find((x) => x.point === c.point)?.valeurs ?? []) as [number, Nombre][]) : null} heures={heures} de={d?.debut} a={d?.fin} />)}</div>}
      {aerer.length > 0 && <div className="conseil-dedans"><Conseils liste={aerer} /></div>}
    </Carte>
  );
}
/** Les pièces apprises par le planificateur, heure par heure sur 24 h. */
function Prevues({ cases, clim }: { cases: Case[]; clim: Clim }) {
  const maintenant = useMaintenant(60000), l = clim.prevues.flatMap((p) => { const c = cases.find((x) => x.lieu === p.lieu && !x.sonde); return c ? [[c, p] as [Case, PiecePrevue]] : []; });
  if (!l.length) return <p className="petit att" style={{ margin: 0 }}>Une pièce est prévue après cinq jours de mesures de son capteur.</p>;
  return (
    <div className="mesures">{l.map(([c, p]) => {
      const [extremes, erreur] = prevueEnMots(p, maintenant);
      return (
        <div key={c.cle}>
          <div className="petit att">{c.sur}</div>
          <div className="fort">{c.nom}</div>
          <div className="grand tab">{c.temperature === null ? ABSENT : `${nombre(c.temperature, 1)}°`}</div>
          <Etincelle valeurs={p.points} min={p.min.c - 0.5} max={p.max.c + 0.5} couleur="--m-chaud" maintenant={maintenant} de={p.points[0][0]} jusqua={p.points[p.points.length - 1][0]} libelle={`${c.nom}, 24 h à venir : ${extremes.join(' ; ')}`} />
          {extremes.map((x) => <div key={x} className="petit tab">{x}</div>)}
          {erreur && <div className="petit att">{erreur}</div>}
        </div>
      );
    })}</div>
  );
}
function UneCase({ c, courbe, heures, de, a }: { c: Case; courbe: [number, Nombre][] | null; heures: number; de?: number; a?: number }) {
  const maintenant = useMaintenant(60000), [humidite, avis] = humiditeEnMots(c.humidite, c.dehors), v = useMemo(() => (courbe ?? []).map((x) => x[1]).filter((x): x is number => x !== null), [courbe]), bas = Math.min(...v), haut = Math.max(...v);
  return (
    <div className={c.q === 'perimee' || c.q === 'absente' ? 'att' : undefined}>
      <div className="petit att">{c.sur}</div>
      <div className="fort">{c.nom}</div>
      <div className="grand tab">{c.temperature === null ? ABSENT : `${nombre(c.temperature, 1)}°`}</div>
      {heures === 0 ? <div className="petit att">{c.sonde ? <Puce texte="Sonde de l’unité" qualite="estimee" /> : <>{humidite}{avis && <> · <b>{avis}</b></>}</>}</div>
        : courbe === null ? <Silhouette hauteur={64} /> : !v.length ? <div className="petit att">Pas de courbe.</div>
          : <><Etincelle valeurs={courbe} min={bas - 0.5} max={haut + 0.5} couleur="--m-chaud" maintenant={maintenant} de={de} jusqua={a} libelle={`${c.nom} : de ${etendue(courbe)}`} /><div className="petit att tab">{etendue(courbe)}</div></>}
    </div>
  );
}
