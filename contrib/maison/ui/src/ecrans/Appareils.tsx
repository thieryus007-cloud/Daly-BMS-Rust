import { useMemo, useState } from 'react';
import { Carte } from '../composants/Carte';
import { Charge } from '../composants/Listes';
import { Entete } from '../composants/Entete';
import { Icone } from '../composants/Icone';
import { Segments } from '../composants/Segments';
import { Attente, Silhouette } from '../composants/Silhouette';
import { useVersFeuille } from '../composants/Tuile';
import { Vide } from '../composants/Vide';
import { useMaintenant, useSujet, useValeurs } from '../crochets';
import { heure, pourcent } from '../format';
import { useListe } from '../preferences';
import { couleurLampe, estDate, LUS, presenter } from '../presenter';
import { Lien, remplacer, useRoute } from '../routes';
import { filtrer, GENRES, groupes, lus, phrase, rangees, type LirePoint, type Rangee, type Vue } from './appareils/calculs';

const BASSE_PCT = 15;
const VIDES: Record<Vue, string> = { tous: 'Aucun appareil ne correspond.', injoignables: 'Tous les appareils répondent.', piles: 'Aucune pile à suivre.', masques: 'Aucun appareil masqué.' };

/** Tous les appareils : où ils sont, ce qu'ils font, depuis quand (docs/dashboards/ecrans/06-appareils.md § 1). */
export default function Appareils() {
  const r = useSujet('registre'), { parametres } = useRoute(), ids = useMemo(() => r?.objets.flatMap(lus) ?? [], [r]), lire = useValeurs(ids), maintenant = useMaintenant(10000), habituels = useListe('intermittents'), [refus, setRefus] = useState<string | null>(null);
  if (!r) return <><Entete titre="Appareils" phrase={<Attente />} /><Silhouette hauteur={420} /></>;
  const lu = (c: string) => parametres.get(c) ?? '', vue = (['injoignables', 'piles', 'masques'].includes(lu('vue')) ? lu('vue') : 'tous') as Vue, tous = rangees(r, lire);
  const mettre = (c: string, v: string) => { const q = new URLSearchParams(parametres); if (v) q.set(c, v); else q.delete(c); const s = q.toString(); remplacer(`/appareils${s ? `?${s}` : ''}`); };
  const l = filtrer(tous, { q: lu('q'), vue, genre: lu('genre'), etage: lu('etage') }), masques = tous.some((x) => x.o.masque);
  const vues: (readonly [Vue, string])[] = [['tous', 'Tous'], ['injoignables', 'Injoignables'], ['piles', 'Piles'], ...(masques || vue === 'masques' ? [['masques', 'Masqués'] as const] : [])];
  const genres = (Object.keys(GENRES) as (keyof typeof GENRES)[]).filter((g) => tous.some((x) => x.o.genre === g)), etages = [...new Set(tous.map((x) => x.etage))];
  const oublier = (id: string) => { setRefus(null); void habituels.changer((x) => x.filter((i) => i !== id)).then(setRefus); };
  return (
    <>
      <Entete titre="Appareils" phrase={phrase(tous)} />
      <div className="filtres">
        <label className="saisie recherche"><Icone nom="search" /><input type="search" placeholder="Nom, pièce, genre" aria-label="Rechercher un appareil" value={lu('q')} onChange={(e) => mettre('q', e.target.value)} /></label>
        <Segments libelle="Vue" valeurs={vues} actif={vue} surChoix={(v) => mettre('vue', v === 'tous' ? '' : v)} />
        <select className="saisie" aria-label="Genre" value={lu('genre')} onChange={(e) => mettre('genre', e.target.value)}><option value="">Tous les genres</option>{genres.map((g) => <option key={g} value={g}>{GENRES[g]}</option>)}</select>
        <select className="saisie" aria-label="Étage" value={lu('etage')} onChange={(e) => mettre('etage', e.target.value)}><option value="">Tous les étages</option>{etages.map((e) => <option key={e}>{e}</option>)}</select>
      </div>
      {refus && <p className="petit defaut" role="alert">{refus}</p>}
      <Carte>
        {!l.length ? <Vide texte={VIDES[vue]} /> : (
          <table className="appareils">
            <caption className="hors-vue">Appareils de la maison</caption>
            <thead><tr>{['Appareil', 'Pièce', 'État', 'Dernier changement', 'Pile'].map((c) => <th key={c} scope="col">{c}</th>)}</tr></thead>
            {groupes(l, vue).map(([titre, x]) => (
              <tbody key={titre}>
                {titre && <tr className="groupe"><th colSpan={5} scope="rowgroup">{titre}</th></tr>}
                {x.map((g) => <Une key={g.o.id} g={g} lire={lire} maintenant={maintenant} vue={vue} surOubli={vue === 'injoignables' && habituels.liste?.includes(g.o.id) ? () => oublier(g.o.id) : undefined} />)}
              </tbody>
            ))}
          </table>
        )}
      </Carte>
    </>
  );
}

function Une({ g: { o, zone, pile, joignable }, lire, maintenant, vue, surOubli }: { g: Rangee; lire: LirePoint; maintenant: number; vue: Vue; surOubli?: () => void }) {
  const vers = useVersFeuille(), point = (c: string) => lire(`${o.id}/${c}`), p = presenter(o, point, maintenant), ts = LUS[o.genre].map(point).find((v) => v !== undefined)?.ts, basse = pile !== null && pile < BASSE_PCT;
  return (
    <tr>
      <th scope="row"><span className={`ronde ${p.classes}`} style={{ '--g': p.lueur ? `rgb(${couleurLampe(point) ?? 'var(--m-lueur)'})` : p.couleur && `var(${p.couleur})` } as React.CSSProperties}><Icone nom={p.icone} /></span><span className="col" style={{ gap: 0 }}><Lien className="etire coupe-txt" vers={vers(o.id)}>{o.court}</Lien><span className="petit att coupe-txt id">{o.id.startsWith('ble:') ? 'Capteur Bluetooth' : o.id}</span></span></th>
      <td className="ou">{zone?.nom ?? 'Sans lieu'}</td>
      <td className={joignable ? 'etat' : 'etat att'}>{p.etat}{!joignable && o.intermittent && vue === 'injoignables' && <> · Habituel</>}{surOubli && <button type="button" className="lien" onClick={surOubli}>Ne plus considérer comme habituel</button>}</td>
      <td className="quand att tab">{ts && estDate(o) ? heure(ts, maintenant) : ''}</td>
      <td className="pile-c">{pile !== null && (vue === 'piles' ? <span className={basse ? 'ligne fort' : 'ligne'}><Charge pct={pile} nom={`de la pile, ${o.court}`} /><span className="tab">{pourcent(pile)}</span></span> : <span className={basse ? 'tab fort' : 'tab'}>{pourcent(pile)}</span>)}</td>
    </tr>
  );
}
