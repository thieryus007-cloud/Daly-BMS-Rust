import { useEffect } from 'react';
import { Fenetre } from '../../composants/Fenetre';
import { envoyer } from '../../envoi';
import { useLecture } from '../../lecture';
import type { Avis } from './GrandLecteur';
import { emporte, type Copies } from './emporte';

/** Demande confirmation en disant ce qui part, puis met le morceau à la corbeille. `surFin` : le message à montrer. */
export function Supprimer({ titre, surFin, surFermeture }: { titre: { id: number; titre: string }; surFin: (a: Avis) => void; surFermeture: () => void }) {
  const { donnees, erreur } = useLecture<Copies>(`musique/copies/${titre.id}`, 60);
  useEffect(() => { if (erreur && !donnees) { surFin({ texte: `Suppression impossible : ${erreur}` }); surFermeture(); } }, [erreur, donnees]);
  const remettre = async (id: number) => { const r = await envoyer('POST', `musique/remettre/${id}`, {}); surFin({ texte: r.erreur ?? `« ${titre.titre} » est remis.` }); };
  const supprimer = async () => {
    const r = await envoyer<{ corbeille: number }>('POST', `musique/supprimer/${titre.id}`, {}), n = r.donnees?.corbeille;
    surFin(n === undefined ? { texte: `Suppression impossible : ${r.erreur ?? 'réponse inattendue'}` } : { texte: `« ${titre.titre} » est supprimé.`, geste: { nom: 'Remettre', faire: () => void remettre(n) } });
  };
  return donnees && <Fenetre danger titre={`Supprimer « ${titre.titre} » ?`} texte={emporte(donnees)} action="Supprimer" sinon="Annuler" surAction={() => void supprimer()} surFermeture={surFermeture} />;
}
