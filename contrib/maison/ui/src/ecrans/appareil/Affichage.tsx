import { useState } from 'react';
import { Icone } from '../../composants/Icone';
import { Interrupteur } from '../../composants/Interrupteur';
import { ajouter, FAVORIS_MAX, nommer, PLEIN, retirer } from '../../favoris';
import { useListe, usePreference } from '../../preferences';
import { pageExistante } from '../../routes';
import type { Objet } from '../../types';

const NOMS: Record<string, string> = {};
/** Comment cet appareil se montre sur tous les écrans de la maison (ecrans/06-appareils.md § 4). */
export function Affichage({ o }: { o: Objet }) {
  const courts = usePreference<Record<string, string>>('courts', NOMS), favoris = useListe('favoris'), masques = useListe('masques'), habituels = useListe('intermittents');
  const [saisi, setSaisi] = useState<string | null>(null), [message, setMessage] = useState<string | null>(null), garde = courts.valeur?.[o.id] ?? '';
  const nom = () => { if (saisi === null) return; const n = saisi.trim(); setSaisi(null); if (n !== garde) { setMessage(null); void courts.changer((l) => nommer(l, o.id, n)).then(setMessage); } };
  const dans = (p: typeof favoris) => p.liste?.includes(o.id) ?? false;
  const mettre = (p: typeof favoris, oui: boolean) => { setMessage(null); void p.changer((l) => (oui ? [...retirer(l, o.id), o.id] : retirer(l, o.id))).then(setMessage); };
  const favori = (oui: boolean) => { if (oui && (favoris.liste?.length ?? 0) >= FAVORIS_MAX) { setMessage(PLEIN); return; } setMessage(null); void favoris.changer((l) => (oui ? ajouter(l, o.id) : retirer(l, o.id))).then(setMessage); };
  // Ce que la configuration du service décide ne se défait pas d'ici.
  const rang = (titre: string, texte: string, marche: boolean, fige: boolean, choix: (v: boolean) => void) => <div className="rang paire"><span className="col" style={{ gap: 0 }}><span>{titre}</span><span className="petit att">{texte}</span></span><Interrupteur marche={marche} libelle={titre} desactive={fige} surChoix={choix} /></div>;
  return (
    <>
      <label className="champ-nom"><span>Nom court</span><input className="saisie" type="text" maxLength={14} placeholder={garde ? '' : o.court} disabled={!courts.valeur} value={saisi ?? garde} onChange={(e) => setSaisi(e.target.value)} onBlur={nom} onKeyDown={(e) => { if (e.key === 'Enter') e.currentTarget.blur(); }} /><span className="petit att">14 caractères au plus. Vide, l’appareil reprend son nom d’origine.</span></label>
      <div className="liste">
        {rang('Dans les favoris', 'Sur l’Accueil de tous les écrans.', dans(favoris), !favoris.liste, favori)}
        {rang('Masqué des écrans', 'Reste dans Appareils ; ses alarmes et sa pile restent signalées.', o.masque || dans(masques), !masques.liste || (o.masque && !dans(masques)), (v) => mettre(masques, v))}
        {rang('Absence habituelle', 'S’il ne répond plus, ce n’est pas une anomalie.', o.intermittent || dans(habituels), !habituels.liste || (o.intermittent && !dans(habituels)), (v) => mettre(habituels, v))}
      </div>
      {message && <div className="echec-ligne" role="alert"><Icone nom="info" /><span>{message}</span></div>}
      <a className="lien" href={pageExistante(':8092/#/appareils/lieux')}>Changer le nom ou la pièce<Icone nom="external-link" /></a>
    </>
  );
}
