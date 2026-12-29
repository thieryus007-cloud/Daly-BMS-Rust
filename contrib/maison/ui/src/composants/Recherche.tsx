import * as Dialogue from '@radix-ui/react-dialog';
import { useEffect, useMemo, useRef, useState, type KeyboardEvent } from 'react';
import { useActives, useCommande, useMaintenant, usePoints, useSujet, useValeurs } from '../crochets';
import { allumees } from '../ecrans/lumieres/calculs';
import { PAGES } from '../ecrans/Plus';
import { eteindre } from '../extinction';
import { LUS, permis, presenter } from '../presenter';
import { fermerRecherche } from '../raccourcis';
import { chercher, GENRE_DIT, indexer, sansTexte, type Entree } from '../recherche';
import { aller, ECRANS, pageExistante } from '../routes';
import { basculerTheme, useForce, useSombre } from '../theme';
import type { Objet } from '../types';
import { Icone } from './Icone';
import { Interrupteur } from './Interrupteur';
import { useBascule, useVersFeuille } from './Tuile';

const CLE = 'maison.recherche', GARDES = 5;
const derniers = (): string[] => { try { const l = JSON.parse(localStorage.getItem(CLE) ?? '[]'); return Array.isArray(l) ? l.filter((x) => typeof x === 'string') : []; } catch { return []; } };
const retenir = (cle: string) => { try { localStorage.setItem(CLE, JSON.stringify([cle, ...derniers().filter((x) => x !== cle)].slice(0, GARDES))); } catch { /* navigation privée */ } };

/** Fenêtre de recherche : appareils, pièces, écrans, automatismes, actions et pages existantes (ecrans/13-plus-recherche-telephone.md § 3). */
export default function Recherche() {
  const r = useSujet('registre'), a = useSujet('automatismes'), actives = useActives(), sombre = useSombre(), force = useForce(), vers = useVersFeuille(), [q, setQ] = useState(''), [rang, setRang] = useState(0), [recents] = useState(derniers), liste = useRef<HTMLUListElement>(null);
  const lire = useValeurs(r?.objets.filter((o) => o.genre === 'lampe').map((o) => `${o.id}/on`) ?? []), allume = r ? allumees(r, lire) : [], n = allume.length;
  const index = useMemo(() => indexer(r, a, {
    ecrans: ECRANS.filter((e) => e.rail || e.plus), pages: PAGES,
    actions: [
      ...(actives === 'non' ? [] : [['eteindre', 'Tout éteindre', n ? `${n} lampe${n > 1 ? 's' : ''} allumée${n > 1 ? 's' : ''}` : 'Toutes les lampes sont éteintes', 'lightbulb'] as [string, string, string, string]]),
      ...(force ? [] : [['theme', sombre ? 'Passer en thème clair' : 'Passer en thème sombre', 'Cet appareil', sombre ? 'sun' : 'moon'] as [string, string, string, string]]),
      ['favoris', 'Modifier les favoris', 'Accueil', 'star'],
    ],
  }), [r, a, actives, n, sombre, force]);
  const l = q.trim() ? chercher(q, index) : sansTexte(index, recents), actif = Math.min(rang, l.length - 1);
  useEffect(() => { liste.current?.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' }); }, [actif, q]);
  const choisir = (x: Entree) => {
    retenir(x.cle); fermerRecherche();
    if (x.genre === 'appareil') aller(vers(x.id));
    else if (x.genre === 'automatisme') aller(vers(x.id, 'automatisme'));
    else if (x.genre === 'piece') aller(`/pieces/${encodeURIComponent(x.id)}`);
    else if (x.genre === 'ecran') aller(x.id);
    else if (x.genre === 'page') location.href = pageExistante(x.id);
    else if (x.id === 'eteindre') void eteindre(actives === 'oui' ? allume : []);
    else if (x.id === 'theme') basculerTheme();
    else aller(vers('liste', 'favoris'));
  };
  const touche = (e: KeyboardEvent) => {
    const pas = e.key === 'ArrowDown' ? 1 : e.key === 'ArrowUp' ? -1 : 0;
    if (pas && l.length) { e.preventDefault(); setRang((actif + pas + l.length) % l.length); }
    if (e.key === 'Enter' && l[actif]) { e.preventDefault(); choisir(l[actif]); }
  };
  return (
    <Dialogue.Root open onOpenChange={(o) => { if (!o) fermerRecherche(); }}>
      <Dialogue.Portal>
        <Dialogue.Overlay className="voile haut">
          <Dialogue.Content className="chercher-f" aria-describedby={undefined}>
            <Dialogue.Title className="hors-vue">Rechercher dans la maison</Dialogue.Title>
            <div className="champ-cherche">
              <Icone nom="search" />
              <input type="text" inputMode="search" enterKeyHint="go" autoComplete="off" spellCheck={false} placeholder="Appareil, pièce, écran, action" role="combobox" aria-expanded="true" aria-controls="trouves" aria-autocomplete="list" aria-label="Rechercher"
                aria-activedescendant={l.length ? `trouve-${actif}` : undefined} value={q} onChange={(e) => { setQ(e.target.value); setRang(0); }} onKeyDown={touche} />
              <Dialogue.Close className="fermer" aria-label="Fermer"><Icone nom="x" /></Dialogue.Close>
            </div>
            <ul id="trouves" role="listbox" aria-label="Résultats" ref={liste}>
              {l.map((x, i) => { const o = x.genre === 'appareil' ? r?.objets.find((y) => y.id === x.id) : undefined; return (
                <li key={x.cle} id={`trouve-${i}`} role="option" aria-selected={i === actif} onPointerMove={() => { if (i !== actif) setRang(i); }} onClick={() => choisir(x)}>
                  <Icone nom={x.icone} />
                  <span className="col" style={{ gap: 0 }}><span className="fort coupe-txt">{x.nom}</span>{x.sous && <span className="petit att coupe-txt">{x.sous}</span>}</span>
                  {o ? <Appareil o={o} /> : <span className="petit att quoi">{GENRE_DIT[x.genre]}</span>}
                </li>
              ); })}
            </ul>
            {!l.length && <p className="att rien" role="status">Rien ne correspond à « {q.trim()} ».</p>}
            <p className="aide petit att" aria-hidden="true"><kbd>↑</kbd><kbd>↓</kbd> choisir <kbd>Entrée</kbd> ouvrir <kbd>Échap</kbd> fermer</p>
          </Dialogue.Content>
        </Dialogue.Overlay>
      </Dialogue.Portal>
    </Dialogue.Root>
  );
}

/** État d'un appareil trouvé, et son interrupteur s'il en a un : il se commande sans quitter la recherche. */
function Appareil({ o }: { o: Objet }) {
  const lire = usePoints(o.id, LUS[o.genre]), maintenant = useMaintenant(10000), actives = useActives(), [marche] = useCommande(o.id, 'on'), [niveau] = useCommande(o.id, 'brightness_pct');
  const c = { actives, marche, niveau }, p = presenter(o, lire, maintenant, c), a = permis(o, lire, c), w = lire('power_w')?.v, { basculer, fenetre } = useBascule(o, typeof w === 'number' ? w : null);
  return <span className="ligne quoi" onClick={(e) => { if ((e.target as Element).closest('button')) e.stopPropagation(); }}><span className="petit att coupe-txt">{p.etat}</span>{a && <Interrupteur marche={a.marche} libelle={o.court} desactive={a.desactive} surChoix={basculer} />}{fenetre}</span>;
}
