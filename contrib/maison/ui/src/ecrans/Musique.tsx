import { useState, type ReactNode } from 'react';
import { Carte } from '../composants/Carte';
import { Entete } from '../composants/Entete';
import { Icone } from '../composants/Icone';
import { Attente, Silhouette } from '../composants/Silhouette';
import { Vide } from '../composants/Vide';
import { useActives, useCommande, useMaintenant, useSujet } from '../crochets';
import { heure, nombre } from '../format';
import { useLecture, type Lecture } from '../lecture';
import { pageExistante } from '../routes';
import type { Album, ListesMusique, TitreEcoute } from '../types';
import { Empeche } from './appareil/Lampe';
import { ENCEINTE, Pochette } from './appareil/Lecteur';
import { GrandLecteur } from './musique/GrandLecteur';

const titres = (n: number) => (n ? `${nombre(n)} titre${n > 1 ? 's' : ''}` : 'Aucun titre');
const SUITES = [['ensuite', 'Lire ensuite'], ['ajouter', 'Ajouter à la file']] as const;

/** Télécommande de la musique ; la bibliothèque complète reste dans sa page (ecrans/08-musique.md). */
export default function Musique() {
  const l = useSujet('musique'), actives = useActives(), id = l?.titre?.id ?? 0, [range, setRange] = useState(0);
  const listes = useLecture<ListesMusique>('musique/listes', 10, range), albums = useLecture<Album[]>('musique/albums', 10), recents = useLecture<TitreEcoute[]>('musique/historique', 5, id), maintenant = useMaintenant(60000);
  if (!l) return <Attente />;
  const muet = l.etat === 'absente', fige = actives !== 'oui' || muet;
  const phrase = muet ? 'L’enceinte n’est pas connectée.' : l.etat === 'lecture' && l.titre ? 'En lecture.' : l.etat === 'pause' ? 'En pause.' : 'Rien ne joue.';
  return (
    <>
      <Entete titre="Musique" phrase={phrase} droite={<a className="btn pousse ouvrir" href={pageExistante(':8092/musique/')} aria-label="Ouvrir la bibliothèque"><span>Ouvrir la bibliothèque</span><Icone nom="external-link" /></a>} />
      <div className="grille musique">
        <section className="carte g-5 col lecteur-carte" aria-label="Lecteur"><GrandLecteur l={l} surListe={() => setRange((n) => n + 1)} /><Empeche joignable={!muet} actives={actives} /></section>
        <div className="g-7 pile">
          <Carte titre="Listes du moment">{contenu(listes, 200, (x) => <div className="listes-m">{x.auto.map((a) => <Choix key={a.cle} corps={{ auto: a.cle }} nom={a.nom} sous={a.contenu} fin={titres(a.titres)} vide={!a.titres} fige={fige} />)}</div>)}</Carte>
          {listes.donnees && listes.donnees.listes.length > 0 && <Carte titre="Mes listes"><div className="listes-m">{listes.donnees.listes.map((x) => <Choix key={x.id} corps={{ liste: x.id }} nom={x.nom} fin={titres(x.titres)} vide={!x.titres} fige={fige} />)}</div></Carte>}
          <Carte titre="Albums">{contenu(albums, 180, (x) => (x.length ? <div className="albums">{x.map((a) => <Choix key={a.id} corps={{ album: a.id }} nom={a.album} sous={a.artiste ?? undefined} pochette={a.pochette_de} fige={fige} />)}</div> : <Vide icone="disc-3" texte="Aucun album dans la bibliothèque." />))}</Carte>
          <Carte titre="Écoutés récemment">{contenu(recents, 220, (x) => (x.length ? <div className="listes-m">{x.map((t) => <Choix key={t.titre_id} corps={{ titres: [t.titre_id] }} nom={t.titre} sous={t.artiste ?? undefined} fin={t.debut_ts === null ? '' : heure(t.debut_ts, maintenant)} fige={fige} />)}</div> : <Vide icone="disc-3" texte="Rien n’a encore été écouté." />))}</Carte>
        </div>
      </div>
    </>
  );
}
function contenu<T>(l: Lecture<T>, hauteur: number, dessiner: (x: T) => ReactNode): ReactNode { return l.donnees ? dessiner(l.donnees) : l.erreur ? <Vide icone="cloud-off" texte={l.erreur} /> : <Silhouette hauteur={hauteur} />; }

/** Un appui lance et remplace la file ; « … » propose d'ajouter sans couper ce qui joue. Aucun son ne part sans ce geste. */
function Choix({ corps, nom, sous, fin, pochette, vide, fige }: { corps: Record<string, unknown>; nom: string; sous?: string; fin?: string; pochette?: number | null; vide?: boolean; fige: boolean }) {
  const [c, jouer] = useCommande(ENCEINTE, 'jouer'), [suite, setSuite] = useState(false), [fait, setFait] = useState<string | null>(null), album = pochette !== undefined;
  const mien = c.etape !== 'repos' && JSON.stringify(c.voulu) === JSON.stringify(corps), arret = fige || vide;
  return (
    <div className={album ? 'choix-m album' : 'choix-m'}>
      <button type="button" className="lancer" disabled={arret} aria-label={`Lancer ${nom}`} onClick={() => { setSuite(false); jouer(corps); }}>
        {album ? <Pochette id={pochette} /> : <span className="disque"><Icone nom={mien && c.etape === 'demande' ? 'refresh-cw' : 'play'} /></span>}
        <span className="col" style={{ gap: 0, minWidth: 0 }}><span className="fort coupe-txt" title={nom}>{nom}</span>{(sous || mien) && <span className="petit att coupe-txt">{mien ? (c.etape === 'demande' ? 'Lancement…' : c.etape === 'echec' ? c.message : '') : sous}</span>}</span>
        {fin && <span className="petit att tab fin">{fin}</span>}
      </button>
      <button type="button" className="encore-m" disabled={arret} aria-expanded={suite} aria-label={`${nom} : autres choix`} onClick={() => { setSuite(!suite); setFait(null); }}><Icone nom="ellipsis" /></button>
      {suite && <div className="suites">{fait ? <span className="petit" role="status">{fait}</span> : SUITES.map(([cle, texte]) => <Ajouter key={cle} cle={cle} texte={texte} corps={corps} surFait={(t) => setFait(t)} />)}</div>}
    </div>
  );
}
function Ajouter({ cle, texte, corps, surFait }: { cle: 'ensuite' | 'ajouter'; texte: string; corps: Record<string, unknown>; surFait: (t: string) => void }) {
  const [, envoyer] = useCommande(ENCEINTE, cle);
  return <button type="button" className="btn" onClick={() => { envoyer(corps); surFait(cle === 'ensuite' ? 'Ce sera lu ensuite.' : 'Ajouté à la file.'); }}>{texte}</button>;
}
