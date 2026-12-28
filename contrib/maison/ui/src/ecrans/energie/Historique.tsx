import { useMemo, type CSSProperties } from 'react';
import { Carte } from '../../composants/Carte';
import { Icone } from '../../composants/Icone';
import { Segments, useChoix } from '../../composants/Segments';
import { Silhouette } from '../../composants/Silhouette';
import { Tableau } from '../../composants/Tableau';
import { Vide } from '../../composants/Vide';
import { useMaintenant, useSujet } from '../../crochets';
import { cleJour, dateLongue, jourCourt, jourDe, periodeDe, type Genre } from '../../dates';
import { Barres, BarresJour, MinMax } from '../../dessins/BarresJour';
import { ABSENT, argent, energie as kwh, nombre, pourcent, temperature } from '../../format';
import { useJours, type JourEnergie } from '../../lecture';
import { aller, Lien, useRoute } from '../../routes';
import type { Nombre } from '../../types';
import { USAGES } from '../../usages';
import { autonomieSolaire, comparer, plusBas, ranger, somme } from './calculs';
import { Paires } from '../../composants/Listes';

const VUES = [['graphique', 'Graphique'], ['tableau', 'Tableau']] as const;
const REPERE_RESERVE = { v: 20, nom: 'réserve 20 %' }, BORNES: [number, number] = [0, 100];
const adresse = (genre: Genre, debut: string) => `/energie/historique?periode=${genre}&debut=${debut}`;
const court = (cle: string) => jourCourt(jourDe(cle)!);

export default function Historique() {
  const { parametres } = useRoute(), maintenant = useMaintenant(60000), genre: Genre = parametres.get('periode') === 'mois' ? 'mois' : 'semaine', debut = parametres.get('debut'), auj = cleJour(maintenant);
  const p = useMemo(() => periodeDe(genre, debut, maintenant), [genre, debut, auj]), [vue, setVue] = useChoix('maison.historique', VUES);
  const lu = useJours(p.avant[0], p.jours[p.jours.length - 1]), eur = useSujet('plan')?.resume.eur_kwh ?? null;
  const { jours, avant } = useMemo(() => ({ jours: ranger(p.jours, lu.donnees?.jours ?? []), avant: ranger(p.avant, lu.donnees?.jours ?? []) }), [p, lu.donnees]);
  const fleche = (vers: string | null, icone: 'chevron-left' | 'chevron-right', nom: string) => (vers ? <Lien className="btn carre" vers={adresse(genre, vers)} aria-label={nom}><Icone nom={icone} /></Lien> : <button className="btn carre" disabled aria-label={nom}><Icone nom={icone} /></button>);
  const premier = lu.donnees?.premier ? jourDe(lu.donnees.premier) : null, nom = genre === 'mois' ? 'Mois' : 'Semaine', debutConnu = premier !== null && premier > p.debut;
  const csv = `/api/v1/maison/energie/jours?debut=${p.jours[0]}&fin=${p.jours[p.jours.length - 1]}&format=csv`;
  return (
    <>
      <div className="ligne outils-periode">
        <nav className="segments" aria-label="Durée">
          <Lien vers="/energie/jour">Jour</Lien>
          {([['semaine', 'Semaine'], ['mois', 'Mois']] as const).map(([g, t]) => <Lien key={g} vers={adresse(g, cleJour(Math.max(p.debut, 0)))} aria-current={g === genre ? 'page' : undefined}>{t}</Lien>)}
        </nav>
        <div className="ligne navig">{fleche(premier !== null && premier < p.debut ? p.precedente : null, 'chevron-left', `${nom} précédent${genre === 'mois' ? '' : 'e'}`)}<span className="fort">{p.titre}</span>{fleche(p.suivante, 'chevron-right', `${nom} suivant${genre === 'mois' ? '' : 'e'}`)}</div>
        <div className="ligne pousse droite-outils"><Segments libelle="Affichage" valeurs={VUES} actif={vue} surChoix={setVue} /><a className="btn" href={csv} download aria-label="Télécharger (CSV)"><Icone nom="download" /><span className="tel-cache">Télécharger (CSV)</span><span className="tel-seul">CSV</span></a></div>
      </div>
      {!lu.donnees ? (lu.erreur ? <Vide icone="cloud-off" texte={lu.erreur} /> : <Silhouette hauteur={360} />) : !jours.some(Boolean) ? (
        <Carte titre={p.titre}><Vide icone="info" texte={`Pas de relevé.${premier ? ` L’historique commence le ${dateLongue(premier)}.` : ''}`} /></Carte>
      ) : (
        <div className="grille">
          {vue === 'tableau' ? <Carte classe="g-12" titre="Jour par jour"><Chiffres cles={p.jours} jours={jours} /></Carte> : (
            <Carte classe="g-8" titre="Production et consommation">
              <BarresJour cles={p.jours} jours={jours} aujourdhui={auj} surJour={(c) => aller(`/energie/jour?jour=${c}`)} libelle={`Production et consommation par jour, ${p.titre} : ${kwh(somme(jours, 'pv_kwh'))} et ${kwh(somme(jours, 'maison_kwh'))}`} />
              <div className="legende"><span><i className="carre" style={{ '--c': 'var(--m-solaire)' } as CSSProperties} />Production</span>{USAGES.map((u) => <span key={u.id}><i className="carre" style={{ '--c': `var(${u.couleur})` } as CSSProperties} />{u.nom}</span>)}</div>
              {debutConnu && <div className="petit att" style={{ marginTop: 8 }}>L’historique commence le {dateLongue(premier)}.</div>}
            </Carte>
          )}
          <div className={vue === 'tableau' ? 'g-12 pile' : 'g-4 pile'}>
            <Carte titre={genre === 'mois' ? 'Le mois' : 'La semaine'}><Bilan jours={jours} eur={eur} /></Carte>
            <Carte titre="Ce qui a changé"><Changements phrases={comparer(jours, avant, genre)} /></Carte>
          </div>
          {vue === 'graphique' && (
            <>
              <Carte classe="g-6" titre="Batterie, du plus bas au plus haut"><MinMax cles={p.jours} jours={jours} aujourdhui={auj} min="soc_min_pct" max="soc_max_pct" couleur="--m-batterie" format={pourcent} bornes={BORNES} repere={REPERE_RESERVE} libelle="Charge de la batterie par jour, du plus bas au plus haut" /></Carte>
              <Carte classe="g-6" titre="Dehors et chauffage">
                <div className="petit att">Température dehors, du plus bas au plus haut</div>
                <MinMax cles={p.jours} jours={jours} aujourdhui={auj} min="ext_min_c" max="ext_max_c" couleur="--m-frais" format={temperature} libelle="Température dehors par jour" />
                <div className="petit att" style={{ marginTop: 14 }}>Climatisation, en kWh</div>
                <Barres cles={p.jours} jours={jours} aujourdhui={auj} cle="clim_kwh" couleur="--m-clim" mini={4} format={kwh} libelle="Climatisation" />
              </Carte>
            </>
          )}
        </div>
      )}
    </>
  );
}

function Bilan({ jours, eur }: { jours: (JourEnergie | undefined)[]; eur: Nombre }) {
  const pv = somme(jours, 'pv_kwh'), maison = somme(jours, 'maison_kwh'), bas = plusBas(jours);
  return (
    <Paires liste={[
      ['Production', kwh(pv)], ['Consommation', kwh(maison)], ['Autonomie solaire', pourcent(autonomieSolaire(pv, maison))], ['Soleil sans emploi', kwh(somme(jours, 'perdu_kwh'))],
      eur !== null && maison !== null ? ['Équivalent sur le réseau', <>{argent(maison * eur)} <span className="petit att">à {nombre(eur, 2)} €/kWh</span></>] : null,
      ['Batterie au plus bas', bas ? `${pourcent(bas.pct)}, le ${Number(bas.jour.slice(8))}` : ABSENT],
    ]} />
  );
}
const Changements = ({ phrases }: { phrases: string[] | null }) =>
  phrases === null ? <Vide texte="Pas encore de période à comparer." /> : !phrases.length ? <Vide texte="Presque comme la période précédente." /> : <div className="col" style={{ gap: 8 }}>{phrases.map((t) => <div key={t}>{t}</div>)}</div>;

function Chiffres({ cles, jours }: { cles: string[]; jours: (JourEnergie | undefined)[] }) {
  const k = (cle: string, d = 1) => (j: JourEnergie | undefined) => nombre(j?.valeurs[cle], d);
  const col: [string, (j: JourEnergie | undefined) => string, string?][] = [
    ['Production', k('pv_kwh'), 'pv_kwh'], ['Consommation', k('maison_kwh'), 'maison_kwh'], ...USAGES.map((u): [string, (j: JourEnergie | undefined) => string, string] => [u.nom, k(`${u.id}_kwh`), `${u.id}_kwh`]), ['Sans emploi', k('perdu_kwh'), 'perdu_kwh'],
    ['Batterie min (%)', k('soc_min_pct', 0)], ['Batterie max (%)', k('soc_max_pct', 0)], ['Dehors min (°C)', k('ext_min_c')], ['Dehors max (°C)', k('ext_max_c')],
  ];
  return <Tableau titre="Énergie par jour, en kWh" colonnes={['Jour (kWh)', ...col.map((c) => c[0])]} lignes={cles.map((c, i) => [court(c), ...col.map((x) => x[1](jours[i]))])} total={['Total', ...col.map((x) => (x[2] ? nombre(somme(jours, x[2]), 1) : ''))]} />;
}
