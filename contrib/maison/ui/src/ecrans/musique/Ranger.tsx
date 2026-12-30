import * as Dialogue from '@radix-ui/react-dialog';
import { useState, type FormEvent } from 'react';
import { Silhouette } from '../../composants/Silhouette';
import { envoyer } from '../../envoi';
import { nombre } from '../../format';
import { useLecture } from '../../lecture';
import type { ListesMusique } from '../../types';

/** Met le titre dans une liste existante, ou dans une nouvelle. `surFin` : la phrase à montrer. */
export function Ranger({ titre, surFin, surFermeture }: { titre: { id: number; titre: string }; surFin: (phrase: string) => void; surFermeture: () => void }) {
  const { donnees, erreur } = useLecture<ListesMusique>('musique/listes', 10), [nom, setNom] = useState(''), [enCours, setEnCours] = useState(false), [refus, setRefus] = useState<string | null>(null), listes = donnees?.listes ?? [];
  const mettre = async (ou: { liste: number } | { nom: string }, dit: string) => {
    setEnCours(true); setRefus(null);
    const r = await envoyer<{ ajoutes: number }>('POST', 'musique/ranger', { titre: titre.id, ...ou });
    setEnCours(false);
    if (r.erreur) return setRefus(r.erreur);
    surFin(r.donnees?.ajoutes ? `Ajouté à « ${dit} ».` : `Déjà dans « ${dit} ».`); surFermeture();
  };
  const creer = (e: FormEvent) => { e.preventDefault(); const n = nom.trim(); if (n) void mettre({ nom: n }, n); };
  return (
    <Dialogue.Root open onOpenChange={(o) => { if (!o) surFermeture(); }}>
      <Dialogue.Portal>
        <Dialogue.Overlay className="voile devant">
          <Dialogue.Content className="fenetre vers-liste" aria-describedby={undefined} onOpenAutoFocus={(e) => { e.preventDefault(); (e.currentTarget as HTMLElement).focus(); }}>
            <Dialogue.Title className="titre-feuille">Ajouter « {titre.titre} »</Dialogue.Title>
            {!donnees ? (erreur ? <p className="att" role="alert">{erreur}</p> : <Silhouette hauteur={96} />) : listes.length ? <div className="choix-listes">{listes.map((x) => <button key={x.id} type="button" className="btn" disabled={enCours} onClick={() => void mettre({ liste: x.id }, x.nom)}><span className="coupe-txt">{x.nom}</span><span className="petit att tab">{nombre(x.titres)}</span></button>)}</div> : <p className="att">Vous n’avez pas encore de liste.</p>}
            <form className="col" style={{ gap: 10 }} onSubmit={creer}>
              <label className="champ-nom"><span className="petit att">{listes.length ? 'Ou dans une nouvelle liste' : 'Nouvelle liste'}</span><input className="saisie" type="text" maxLength={100} autoComplete="off" placeholder="Nom de la liste" value={nom} onChange={(e) => setNom(e.target.value)} /></label>
              {refus && <p className="defaut petit" role="alert">{refus}</p>}
              <div className="actions"><button type="submit" className="btn plein" disabled={enCours || !nom.trim()}>Créer et ajouter</button><button type="button" className="btn" onClick={surFermeture}>Annuler</button></div>
            </form>
          </Dialogue.Content>
        </Dialogue.Overlay>
      </Dialogue.Portal>
    </Dialogue.Root>
  );
}
