import { useState, type FormEvent } from 'react';
import { Feuille } from '../../composants/Feuille';
import { Icone } from '../../composants/Icone';
import { annoncer, useSujet } from '../../crochets';
import { envoyer } from '../../envoi';
import { aller } from '../../routes';
import type { EssaiRadar, Registre } from '../../types';
import { adresseValide, compter, metres } from './calculs';

export function ChoixPiece({ r, valeur, surChoix, id }: { r: Registre; valeur: string; surChoix: (v: string) => void; id?: string }) {
  const groupes = [...r.etages].sort((a, b) => b.niveau - a.niveau).map((e) => [e.nom, r.zones.filter((z) => z.etage === e.id)] as const).concat([['Dehors', r.zones.filter((z) => !z.etage)] as const]);
  return (
    <select id={id} className="saisie" value={valeur} onChange={(e) => surChoix(e.target.value)}>
      <option value="">Aucune pour l’instant</option>
      {groupes.map(([nom, l]) => l.length > 0 && <optgroup key={nom} label={nom}>{l.map((z) => <option key={z.id} value={z.id}>{z.nom}</option>)}</optgroup>)}
    </select>
  );
}

/** Un nouveau radar : son adresse suffit. Son modèle, sa pièce et ses réglages sont lus dans la carte ; rien n'y est écrit. */
export function Ajouter({ fermer }: { fermer: () => void }) {
  const r = useSujet('registre'), [adresse, setAdresse] = useState(''), [vu, setVu] = useState<EssaiRadar | null>(null), [nom, setNom] = useState(''), [lieu, setLieu] = useState(''), [occupe, setOccupe] = useState(false), [faute, setFaute] = useState<string | null>(null), [ajoute, setAjoute] = useState<string | null>(null);
  const essayer = async (e: FormEvent) => {
    e.preventDefault();
    if (!adresseValide(adresse)) { setFaute('Une adresse s’écrit en quatre nombres, par exemple 192.168.1.50.'); return; }
    setOccupe(true); setFaute(null);
    const x = await envoyer<EssaiRadar>('POST', 'radars/essai', { adresse: adresse.trim() });
    setOccupe(false); setVu(x.donnees); setFaute(x.erreur ?? (x.donnees?.deja ? `Ce radar est déjà là : ${x.donnees.deja}.` : null)); setNom(x.donnees?.nom ?? '');
  };
  const ajouter = async (e: FormEvent) => {
    e.preventDefault(); setOccupe(true); setFaute(null);
    const x = await envoyer<{ id: string; note: string | null }>('POST', 'radars', { adresse: adresse.trim(), nom: nom.trim() || undefined, lieu: lieu || undefined });
    setOccupe(false);
    if (!x.donnees) { setFaute(x.erreur); return; }
    annoncer(x.donnees.note ?? 'Radar ajouté.');
    // Ajouté, mais sa pièce n'a pas pu être notée : on le dit, et ses réglages permettent de la choisir.
    if (x.donnees.note) { setFaute(x.donnees.note); setAjoute(x.donnees.id); return; }
    voir(x.donnees.id);
  };
  const voir = (chemin: string) => { aller(`/presence/${chemin}`); fermer(); };
  const pret = vu && !vu.deja && !ajoute;
  return (
    <Feuille icone="radar" titre="Ajouter un radar" sous="HLK-LD6001A ou HLK-LD6001B" surFermeture={fermer}>
      <form className="formulaire" onSubmit={(e) => void essayer(e)}>
        <label htmlFor="ip-r">Son adresse IP</label>
        <div className="ligne"><input id="ip-r" className="saisie grande" inputMode="decimal" autoComplete="off" spellCheck={false} placeholder="192.168.1.50" value={adresse} autoFocus onChange={(e) => { setAdresse(e.target.value); setVu(null); setFaute(null); }} /><button className={`btn${pret ? '' : ' plein'}`} disabled={occupe || !adresse.trim()}>{occupe && !vu ? 'Recherche…' : 'Chercher'}</button></div>
        <span className="petit att">Elle est dans la liste des appareils de votre box. Réservez-la pour ce radar, sinon elle peut changer.</span>
      </form>
      {faute && <div className="echec-ligne" role="alert"><Icone nom="triangle-alert" /><span>{faute}</span></div>}
      {ajoute && <button type="button" className="btn plein" onClick={() => voir(`${ajoute}/reglages`)}>Voir ses réglages</button>}
      {pret && r && (
        <form className="formulaire" onSubmit={(e) => void ajouter(e)}>
          <div className="note" role="status"><Icone nom="check" /><span><b>{vu.modele}</b> trouvé.{vu.personnes !== null && ` Il voit ${vu.personnes ? compter(vu.personnes).toLowerCase() : 'une pièce vide'} en ce moment.`}{vu.piece && ` Pièce réglée dans le radar : ${metres(vu.piece.largeur_m)} sur ${metres(vu.piece.longueur_m)}, pose ${vu.piece.mur ? 'au mur' : 'au plafond'}.`}</span></div>
          <label htmlFor="piece-r">Dans quelle pièce ?</label><ChoixPiece id="piece-r" r={r} valeur={lieu} surChoix={setLieu} />
          <label htmlFor="nom-r">Son nom</label><input id="nom-r" className="saisie" maxLength={40} value={nom} onChange={(e) => setNom(e.target.value)} />
          <span className="petit att">Tout se change ensuite dans ses réglages.</span>
          <button className="btn plein" disabled={occupe}>{occupe ? 'Ajout…' : 'Ajouter ce radar'}</button>
        </form>
      )}
    </Feuille>
  );
}
