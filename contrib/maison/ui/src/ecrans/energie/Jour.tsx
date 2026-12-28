import type { CSSProperties } from 'react';
import { Carte } from '../../composants/Carte';
import { Jauge } from '../../composants/Chiffre';
import { Icone } from '../../composants/Icone';
import { Silhouette } from '../../composants/Silhouette';
import { Vide } from '../../composants/Vide';
import { useMaintenant, useSujet } from '../../crochets';
import { cleJour, jourDe, jourLong } from '../../dates';
import { Ruban } from '../../dessins/Ruban';
import { ABSENT, duree, energie as kwh, hhmm, minuit, nombre, pourcent, puissance, temperature } from '../../format';
import { useJours, useLecture } from '../../lecture';
import { Lien } from '../../routes';
import { useRoute } from '../../routes';
import type { Ruban as Donnees } from '../../types';
import { autonomieSolaire, faits } from './calculs';
import { Paires } from '../../composants/Listes';

/** Profondeur des relevés détaillés du serveur Daly. */
const JOURS_DETAILLES = 7;
const adresse = (ts: number) => `/energie/jour?jour=${cleJour(ts)}`;

export default function Jour() {
  const { parametres } = useRoute(), maintenant = useMaintenant(60000), auj = minuit(maintenant), voulu = jourDe(parametres.get('jour')) ?? auj, a = Math.min(voulu, auj);
  const direct = useSujet('ruban'), e = useSujet('synthese')!.energie, enCours = a === auj, bientot = a === minuit(auj, -1) && maintenant < auj + 6 * 3600000, loin = a < minuit(auj, -JOURS_DETAILLES);
  const passe = useLecture<Donnees>(enCours || loin ? null : `ruban?jour=${cleJour(a)}`, 60), r = enCours ? direct : passe.donnees;
  const jours = useJours(cleJour(a), cleJour(a)), v = jours.donnees?.jours[0]?.valeurs ?? {}, x = (k: string) => v[k] ?? null, entre = (bas: number | null, haut: number | null, f: (n: number | null) => string) => (bas === null || haut === null ? ABSENT : nombre(bas, f === temperature ? 1 : 0) === nombre(haut, f === temperature ? 1 : 0) ? f(haut) : `${nombre(bas, f === temperature ? 1 : 0)} à ${f(haut)}`);
  return (
    <>
      <div className="ligne outils-periode">
        <div className="ligne navig">
          {a > minuit(auj, -JOURS_DETAILLES) ? <Lien className="btn carre" vers={adresse(minuit(a, -1))} aria-label="Jour précédent"><Icone nom="chevron-left" /></Lien> : <button className="btn carre" disabled aria-label="Jour précédent"><Icone nom="chevron-left" /></button>}
          <span className="fort">{jourLong(a)}</span>
          {enCours ? <button className="btn carre" disabled aria-label="Jour suivant"><Icone nom="chevron-right" /></button> : <Lien className="btn carre" vers={adresse(minuit(a, 1))} aria-label="Jour suivant"><Icone nom="chevron-right" /></Lien>}
        </div>
        {!enCours && <Lien className="lien" vers="/energie/jour">Aujourd’hui</Lien>}
      </div>
      <div className="grille">
        <Carte classe="ruban g-12" titre="La journée">
          {loin ? <Vide texte={<>Au-delà, l’historique garde les totaux. <Lien vers={`/energie/historique?periode=semaine&debut=${cleJour(a)}`}>Voir la semaine</Lien></>} />
            : r ? <Ruban r={r} energie={enCours ? e : undefined} jour={enCours ? undefined : a} periode="jour" veille hauteur={300} /> : passe.erreur ? <Vide icone="cloud-off" texte={passe.erreur} /> : <Silhouette hauteur={300} />}
          <div className="legende">
            {[['Soleil', '--m-solaire'], ['Maison', '--m-maison'], ['Batterie', '--m-batterie']].map(([n, c]) => <span key={n}><i style={{ '--c': `var(${c})` } as CSSProperties} />{n}</span>)}
            {r?.passe.soleil_prevu_w.some((w) => w !== null) && <span><i className="pt" style={{ '--c': 'var(--m-solaire)' } as CSSProperties} />Prévu la veille</span>}
            {enCours && (r?.futur.ts.length ?? 0) > 0 && <span><i className="pt" style={{ '--c': 'var(--s-texte-attenue)' } as CSSProperties} />Prévu</span>}
          </div>
        </Carte>
        <Carte classe="g-4" titre="Bilan">
          {!jours.donnees ? (jours.erreur ? <Vide icone="cloud-off" texte={jours.erreur} /> : <Silhouette hauteur={340} />) : x('maison_kwh') === null ? <Vide texte="Pas de relevé ce jour-là." /> : (
            <Paires liste={[
              ['Production', kwh(x('pv_kwh'))], ['Consommation', kwh(x('maison_kwh'))], ['Autonomie solaire', pourcent(autonomieSolaire(x('pv_kwh'), x('maison_kwh')))], ['Soleil sans emploi', x('perdu_kwh') === null && (enCours || bientot) ? (enCours ? 'connu demain' : 'connu dans la nuit') : kwh(x('perdu_kwh'))],
              ['Batterie', entre(x('soc_min_pct'), x('soc_max_pct'), pourcent)], ['Pointe', puissance(x('pointe_w'))], ['Consommation de fond', puissance(x('talon_w'))], ['Dehors', entre(x('ext_min_c'), x('ext_max_c'), temperature)],
            ]} />
          )}
        </Carte>
        <Carte classe="g-4" titre="Ce qui s’est passé">
          {loin ? <Vide texte="Le détail de ce jour n’est plus gardé." /> : !r ? <Silhouette hauteur={200} /> : <Chronologie r={r} a={a} maintenant={maintenant} />}
        </Carte>
        <Carte classe="g-4" titre="La prévision de la veille">
          {x('note_prevu_kwh') === null || x('note_reel_kwh') === null ? <Vide texte={enCours ? 'La comparaison sera prête après minuit.' : bientot ? 'La comparaison sera prête dans la nuit, vers 1 h.' : 'Aucune prévision gardée pour ce jour.'} /> : (
            <div className="col" style={{ gap: 10, '--c': 'var(--m-solaire)' } as CSSProperties}>
              <div><span className="grand tab">{nombre(x('note_reel_kwh'), 1)}</span> <span className="att">kWh produits, {nombre(x('note_prevu_kwh'), 1)} annoncés</span></div>
              <Jauge classe="large" libelle="Soleil produit sur le soleil annoncé" valeur={x('note_reel_kwh')!} max={Math.max(x('note_reel_kwh')!, x('note_prevu_kwh')!)} repere={x('note_prevu_kwh')!} />
              <div className="petit att">Sur {nombre(x('note_quarts'))} quarts d’heure. Comparé seulement aux heures sans bridage.</div>
            </div>
          )}
        </Carte>
      </div>
    </>
  );
}

function Chronologie({ r, a, maintenant }: { r: Donnees; a: number; maintenant: number }) {
  const l = faits(r, [a, minuit(a, 1)], maintenant, duree);
  if (!l.length) return <Vide texte="Rien à raconter pour l’instant." />;
  return <div className="liste">{l.map((f) => <div key={f.ts + f.texte} className="rang trace"><Icone nom={f.icone} /><span>{f.texte}</span><span className="tab att petit">{hhmm(f.ts)}</span></div>)}</div>;
}
