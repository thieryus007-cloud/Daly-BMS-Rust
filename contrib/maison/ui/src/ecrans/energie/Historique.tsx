import { useMemo, type CSSProperties } from 'react';
import { Carte } from '../../composants/Carte';
import { Icone } from '../../composants/Icone';
import { Segments, useChoix } from '../../composants/Segments';
import { Silhouette } from '../../composants/Silhouette';
import { Tableau } from '../../composants/Tableau';
import { Vide } from '../../composants/Vide';
import { useMaintenant, useSujet } from '../../crochets';
import { cleJour, cleMois, dateLongue, jourCourt, jourDe, moisDe, moisLong, periodeDe, type Genre } from '../../dates';
import { Barres, BarresJour, BarresOrigine, MinMax, usagesDe } from '../../dessins/BarresJour';
import { ABSENT, argent, energie as kwh, minuit, nombre, pourcent, temperature } from '../../format';
import { useJours, type JourEnergie } from '../../lecture';
import { aller, Lien, useRoute } from '../../routes';
import type { Nombre } from '../../types';
import { ORIGINES, USAGES } from '../../usages';
import { autonomiePeriode, comparer, couverture, moyenneMois, plusBas, plusHaut, ranger, reprise, somme, sommeOrigine } from './calculs';
import { Paires } from '../../composants/Listes';

const VUES = [['graphique', 'Graphique'], ['tableau', 'Tableau']] as const;
const REPERE_RESERVE = { v: 20, nom: 'réserve 20 %' }, BORNES: [number, number] = [0, 100];
const adresse = (genre: Genre, debut: string) => `/energie/historique?periode=${genre}&debut=${debut}`;
const court = (cle: string) => (cle.length === 7 ? moisLong(moisDe(cle)!) : jourCourt(jourDe(cle)!));
/** Mots de chaque durée : onglet, « précédente », carte de la période, tableau. */
const MOTS: Record<Genre, { nom: string; feminin: boolean; carte: string; tableau: string }> = {
  semaine: { nom: 'Semaine', feminin: true, carte: 'La semaine', tableau: 'Jour par jour' }, mois: { nom: 'Mois', feminin: false, carte: 'Le mois', tableau: 'Jour par jour' }, annee: { nom: 'Année', feminin: true, carte: 'L’année', tableau: 'Mois par mois' }, '12mois': { nom: '12 mois', feminin: false, carte: 'Les 12 mois', tableau: 'Mois par mois' },
};
const GENRES = ['semaine', 'mois', 'annee', '12mois'] as const;
/** « le 26 », ou « en mai » dans une année. */
const quand = (cle: string) => (cle.length === 7 ? `en ${moisLong(moisDe(cle)!).split(' ')[0].toLowerCase()}` : `le ${Number(cle.slice(8))}`);

export default function Historique() {
  const { parametres } = useRoute(), maintenant = useMaintenant(60000), genre: Genre = GENRES.find((g) => g === parametres.get('periode')) ?? 'semaine', debut = parametres.get('debut'), auj = cleJour(maintenant);
  const p = useMemo(() => periodeDe(genre, debut, maintenant), [genre, debut, auj]), [vue, setVue] = useChoix('maison.historique', VUES);
  const lu = useJours(p.avant[0], p.jours[p.jours.length - 1]), eur = useSujet('plan')?.resume.eur_kwh ?? null;
  const { jours, avant } = useMemo(() => ({ jours: ranger(p.jours, lu.donnees?.jours ?? []), avant: ranger(p.avant, lu.donnees?.jours ?? []) }), [p, lu.donnees]);
  const fleche = (vers: string | null, icone: 'chevron-left' | 'chevron-right', nom: string) => (vers ? <Lien className="btn carre" vers={adresse(genre, vers)} aria-label={nom}><Icone nom={icone} /></Lien> : <button className="btn carre" disabled aria-label={nom}><Icone nom={icone} /></button>);
  const premier = lu.donnees?.premier ? jourDe(lu.donnees.premier) : null, parMois = p.jours[0].length === 7, mots = MOTS[genre], e = mots.feminin ? 'e' : '', ici = parMois ? cleMois(maintenant) : auj, debutConnu = premier !== null && premier > p.debut;
  const pas = genre === '12mois' ? ['Un mois plus tôt', 'Un mois plus tard'] : [`${mots.nom} précédent${e}`, `${mots.nom} suivant${e}`], repris = reprise(p.jours, jours), origine = ORIGINES.map((o) => ({ ...o, v: sommeOrigine(jours, o.id) ?? 0 })).filter((o) => o.v > 0.05), total = origine.reduce((s, o) => s + o.v, 0);
  // En changeant de durée, on reste sur la date regardée : la fin de la période, ou aujourd'hui.
  const repere = cleJour(Math.min(maintenant, minuit(p.fin, -1)));
  const csv = `/api/v1/maison/energie/${parMois ? 'mois' : 'jours'}?debut=${p.jours[0]}&fin=${p.jours[p.jours.length - 1]}&format=csv`;
  return (
    <>
      <div className="ligne outils-periode">
        <nav className="segments" aria-label="Durée">
          <Lien vers="/energie/jour">Jour</Lien>
          {GENRES.map((g) => <Lien key={g} vers={adresse(g, repere)} aria-current={g === genre ? 'page' : undefined}>{MOTS[g].nom}</Lien>)}
        </nav>
        <div className="ligne navig">{fleche(premier !== null && premier < p.debut ? p.precedente : null, 'chevron-left', pas[0])}<span className="fort">{p.titre}</span>{fleche(p.suivante, 'chevron-right', pas[1])}</div>
        <div className="ligne pousse droite-outils"><Segments libelle="Affichage" valeurs={VUES} actif={vue} surChoix={setVue} /><a className="btn" href={csv} download aria-label="Télécharger (CSV)"><Icone nom="download" /><span className="tel-cache">Télécharger (CSV)</span><span className="tel-seul">CSV</span></a></div>
      </div>
      {!lu.donnees ? (lu.erreur ? <Vide icone="cloud-off" texte={lu.erreur} /> : <Silhouette hauteur={360} />) : !jours.some(Boolean) ? (
        <Carte titre={p.titre}><Vide icone="info" texte={`Pas de relevé.${premier ? ` L’historique commence le ${dateLongue(premier)}.` : ''}`} /></Carte>
      ) : (
        <div className="grille">
          <div className={vue === 'tableau' ? 'g-12 pile' : 'g-8 pile'}>
            {vue === 'tableau' ? <Carte titre={mots.tableau}><Chiffres cles={p.jours} jours={jours} /></Carte> : (
              <Carte titre="Production et consommation">
                <BarresJour cles={p.jours} jours={jours} aujourdhui={ici} surJour={(c) => aller(parMois ? adresse('mois', `${c}-01`) : `/energie/jour?jour=${c}`)} libelle={`Production et consommation par ${parMois ? 'mois' : 'jour'}, ${p.titre} : ${kwh(somme(jours, 'pv_kwh'))} et ${kwh(somme(jours, 'maison_kwh'))}`} />
                <div className="legende"><span><i className="carre" style={{ '--c': 'var(--m-solaire)' } as CSSProperties} />Production</span>{usagesDe(jours).map((u) => <span key={u.id}><i className="carre" style={{ '--c': `var(${u.couleur})` } as CSSProperties} />{u.nom}</span>)}</div>
                {debutConnu && <div className="petit att" style={{ marginTop: 8 }}>L’historique commence le {dateLongue(premier)}.</div>}
                {usagesDe(jours).length > USAGES.length && <div className="petit att" style={{ marginTop: 8 }}>Avant le 22 décembre 2026, seules l’eau chaude et la climatisation ont leur propre mesure.</div>}
                {repris && <div className="petit att" style={{ marginTop: 8 }}>Consommation reprise de Victron VRM {repris} : elle compte aussi les pertes des convertisseurs.</div>}
              </Carte>
            )}
            {vue === 'graphique' && total > 0 && (
              <Carte titre="D’où vient la consommation">
                <BarresOrigine cles={p.jours} jours={jours} aujourdhui={ici} libelle={`Origine de la consommation, ${p.titre} : ${origine.map((o) => `${o.nom.toLowerCase()} ${pourcent((100 * o.v) / total)}`).join(', ')}`} />
                <div className="legende">{origine.map((o) => <span key={o.id}><i className="carre" style={{ '--c': `var(${o.couleur})` } as CSSProperties} />{o.nom} <b className="fort tab">{pourcent((100 * o.v) / total)}</b></span>)}</div>
              </Carte>
            )}
          </div>
          <div className={vue === 'tableau' ? 'g-12 pile' : 'g-4 pile'}>
            <Carte titre={mots.carte}><Bilan genre={genre} cles={p.jours} jours={jours} eur={eur} /></Carte>
            <Carte titre="Ce qui a changé"><Changements phrases={comparer(jours, avant, genre)} /></Carte>
          </div>
          {vue === 'graphique' && (
            <>
              <Carte classe="g-6" titre="Batterie, du plus bas au plus haut"><MinMax cles={p.jours} jours={jours} aujourdhui={ici} min="soc_min_pct" max="soc_max_pct" couleur="--m-batterie" format={pourcent} bornes={BORNES} repere={REPERE_RESERVE} libelle="Charge de la batterie par jour, du plus bas au plus haut" /></Carte>
              <Carte classe="g-6" titre="Dehors et chauffage">
                <div className="petit att">Température dehors, du plus bas au plus haut</div>
                <MinMax cles={p.jours} jours={jours} aujourdhui={ici} min="ext_min_c" max="ext_max_c" couleur="--m-frais" format={temperature} libelle="Température dehors par jour" />
                <div className="petit att" style={{ marginTop: 14 }}>Climatisation, en kWh</div>
                <Barres cles={p.jours} jours={jours} aujourdhui={ici} cle="clim_kwh" couleur="--m-clim" mini={4} format={kwh} libelle="Climatisation" />
              </Carte>
            </>
          )}
        </div>
      )}
    </>
  );
}

function Bilan({ genre, cles, jours, eur }: { genre: Genre; cles: string[]; jours: (JourEnergie | undefined)[]; eur: Nombre }) {
  const pv = somme(jours, 'pv_kwh'), maison = somme(jours, 'maison_kwh'), bas = plusBas(jours), parMois = cles[0].length === 7, reseau = somme(jours, 'reseau_kwh') ?? 0, meilleur = genre === 'semaine' ? null : plusHaut(jours, 'pv_kwh'), gourmand = genre === 'semaine' ? null : plusHaut(jours, 'maison_kwh'), unite = parMois ? 'mois' : 'jour', couvert = genre === 'semaine' ? null : couverture(cles, jours);
  const moyen = (cle: string) => { const m = parMois ? moyenneMois(jours, cle) : null; return m === null ? null : ([cle === 'pv_kwh' ? 'Production par mois' : 'Consommation par mois', <>{kwh(m)} <span className="petit att">en moyenne</span></>] as const); };
  return (
    <Paires liste={[
      ['Production', kwh(pv)], moyen('pv_kwh'), ['Consommation', kwh(maison)], moyen('maison_kwh'), ['Autonomie solaire', pourcent(autonomiePeriode(jours))], reseau > 0.05 ? ['Pris sur le réseau', kwh(reseau)] : null,
      // Le soleil sans emploi n'est estimé que depuis le 22/12/2026 : sur une période plus ancienne, sa somme tromperait.
      somme(jours, 'sans_detail_kwh') ? null : ['Soleil sans emploi', kwh(somme(jours, 'perdu_kwh'))],
      eur !== null && maison !== null ? ['Équivalent sur le réseau', <>{argent(maison * eur)} <span className="petit att">à {nombre(eur, 2)} €/kWh</span></>] : null,
      meilleur && [`Le meilleur ${unite}`, `${kwh(meilleur.v)}, ${quand(meilleur.jour)}`], gourmand && [`Le ${unite} le plus gourmand`, `${kwh(gourmand.v)}, ${quand(gourmand.jour)}`],
      ['Batterie au plus bas', bas ? `${pourcent(bas.pct)}, ${quand(bas.jour)}` : ABSENT],
      couvert ? ['Relevé', couvert] : null,
    ]} />
  );
}
const Changements = ({ phrases }: { phrases: string[] | null }) =>
  phrases === null ? <Vide texte="Pas encore de période à comparer." /> : !phrases.length ? <Vide texte="Presque comme la période précédente." /> : <div className="col" style={{ gap: 8 }}>{phrases.map((t) => <div key={t}>{t}</div>)}</div>;

function Chiffres({ cles, jours }: { cles: string[]; jours: (JourEnergie | undefined)[] }) {
  const mois = cles[0].length === 7;
  const k = (cle: string, d = 1) => (j: JourEnergie | undefined) => nombre(j?.valeurs[cle], d), s = (cle: string) => (l: (JourEnergie | undefined)[]) => somme(l, cle);
  type Ligne = JourEnergie | undefined;
  const col: [string, (j: Ligne) => string, ((l: Ligne[]) => Nombre)?][] = [
    ...(mois ? [['Jours relevés', (j: JourEnergie | undefined) => (j?.compte ? `${j.compte[0]} sur ${j.compte[1]}` : ABSENT)] as [string, (j: JourEnergie | undefined) => string]] : []),
    ['Production', k('pv_kwh'), s('pv_kwh')], ['Consommation', k('maison_kwh'), s('maison_kwh')], ...usagesDe(jours).map((u): [string, (j: Ligne) => string, (l: Ligne[]) => Nombre] => [u.nom, k(`${u.id}_kwh`), s(`${u.id}_kwh`)]),
    ...ORIGINES.filter((o) => (sommeOrigine(jours, o.id) ?? 0) > 0.05).map((o): [string, (j: Ligne) => string, (l: Ligne[]) => Nombre] => [o.nom, (j) => nombre(sommeOrigine([j], o.id), 1), (l) => sommeOrigine(l, o.id)]), ['Sans emploi', k('perdu_kwh'), s('perdu_kwh')],
    ['Batterie min (%)', k('soc_min_pct', 0)], ['Batterie max (%)', k('soc_max_pct', 0)], ['Dehors min (°C)', k('ext_min_c')], ['Dehors max (°C)', k('ext_max_c')],
  ];
  return <Tableau titre={`Énergie par ${mois ? 'mois' : 'jour'}, en kWh`} colonnes={[mois ? 'Mois (kWh)' : 'Jour (kWh)', ...col.map((c) => c[0])]} lignes={cles.map((c, i) => [court(c), ...col.map((x) => x[1](jours[i]))])} total={['Total', ...col.map((x) => (x[2] ? nombre(x[2](jours), 1) : ''))]} />;
}
