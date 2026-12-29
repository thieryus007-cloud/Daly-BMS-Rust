import { useState } from 'react';
import { Feuille } from '../composants/Feuille';
import { Icone } from '../composants/Icone';
import { Silhouette } from '../composants/Silhouette';
import { Vide } from '../composants/Vide';
import { useSujet } from '../crochets';
import { ajouter, deplacer, FAVORIS_MAX, PLEIN, retirer } from '../favoris';
import { useListe } from '../preferences';
import { chercher, indexerAppareils } from '../recherche';
import { fermerFeuille } from '../routes';
import type { Genre } from '../types';

const PROPOSES = 12, UTILES: Genre[] = ['lampe', 'clim', 'prise', 'enceinte', 'eau', 'presence', 'climat', 'mouvement'];
/** Feuille « Favoris », ouverte par `?favoris=` : chaque geste part aussitôt (ecrans/01-accueil.md § 5). */
export default function Favoris() {
  const r = useSujet('registre'), { liste, changer } = useListe('favoris', false), [q, setQ] = useState(''), [message, setMessage] = useState<string | null>(null);
  const faire = (f: (l: string[]) => string[]) => { setMessage(null); void changer(f).then(setMessage); };
  if (!r || !liste) return <Feuille titre="Favoris" icone="star" surFermeture={fermerFeuille}><Silhouette hauteur={320} /></Feuille>;
  const index = indexerAppareils(r), rang = (id: string) => { const i = UTILES.indexOf(r.objets.find((o) => o.id === id)!.genre); return i < 0 ? UTILES.length : i; }, autres = index.filter((x) => !liste.includes(x.id)).sort((a, b) => rang(a.id) - rang(b.id)), trouves = q.trim() ? chercher(q, autres, PROPOSES) : autres.slice(0, PROPOSES);
  return (
    <Feuille titre="Favoris" icone="star" sous={`${liste.length} sur ${FAVORIS_MAX}, dans l’ordre de l’Accueil`} surFermeture={fermerFeuille}>
      {message && <div className="echec-ligne" role="alert"><Icone nom="info" /><span>{message}</span></div>}
      {!liste.length ? <Vide icone="star" texte="Aucun favori pour l’instant." /> : (
        <ol className="liste ranger" aria-label="Favoris">
          {liste.map((id, i) => { const x = index.find((e) => e.id === id), nom = x?.nom ?? 'Appareil retiré'; return (
            <li key={id} className="rang">
              <Icone nom={x?.icone ?? 'circle-dot'} /><span className="col" style={{ gap: 0 }}><span className="fort coupe-txt">{nom}</span><span className="petit att coupe-txt">{x?.sous ?? 'Il n’est plus dans la maison.'}</span></span>
              <span className="outils">
                <button type="button" aria-label={`Monter ${nom}`} disabled={i === 0} onClick={() => faire((l) => deplacer(l, id, -1))}><Icone nom="chevron-up" /></button>
                <button type="button" aria-label={`Descendre ${nom}`} disabled={i === liste.length - 1} onClick={() => faire((l) => deplacer(l, id, 1))}><Icone nom="chevron-down" /></button>
                <button type="button" aria-label={`Retirer ${nom}`} onClick={() => faire((l) => retirer(l, id))}><Icone nom="x" /></button>
              </span>
            </li>
          ); })}
        </ol>
      )}
      <section>
        <h2>Ajouter</h2>
        {liste.length >= FAVORIS_MAX ? <p className="petit att" style={{ margin: 0 }}>{PLEIN}</p> : (
          <>
            <label className="saisie recherche"><Icone nom="search" /><input type="search" placeholder="Nom, pièce, genre" aria-label="Chercher un appareil à ajouter" value={q} onChange={(e) => setQ(e.target.value)} /></label>
            <div className="liste">
              {trouves.map((x) => <button key={x.id} type="button" className="rang" aria-label={`Ajouter ${x.nom}, ${x.sous}`} onClick={() => faire((l) => ajouter(l, x.id))}><Icone nom={x.icone} /><span className="col" style={{ gap: 0 }}><span className="fort coupe-txt">{x.nom}</span><span className="petit att coupe-txt">{x.sous}</span></span><Icone nom="plus" /></button>)}
              {!trouves.length && <Vide texte="Aucun appareil ne correspond." />}
            </div>
          </>
        )}
      </section>
    </Feuille>
  );
}
