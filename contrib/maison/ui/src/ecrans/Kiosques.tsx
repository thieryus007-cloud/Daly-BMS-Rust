import { useState } from 'react';
import { Carte } from '../composants/Carte';
import { Entete } from '../composants/Entete';
import { Icone } from '../composants/Icone';
import { Interrupteur } from '../composants/Interrupteur';
import { Silhouette } from '../composants/Silhouette';
import { useSujet } from '../crochets';
import { usePreference } from '../preferences';
import { Lien } from '../routes';
import type { Registre } from '../types';
import { CASES, NOMS, profil, type Gardes, type NomProfil, type Profil, type Quoi } from './kiosque/calculs';

const AUCUN: Gardes = {};
const DIT: Record<NomProfil, string> = { salon: 'L’heure, la batterie et le ruban du jour.', entree: 'L’heure, l’état de la maison, et ce qui est à traiter ou la coupe.', chambre: 'L’heure en grand, la température de la pièce et le réveil suivant.' };
const POSER = ['Sur l’écran à fixer, ouvrir cette page, puis « Ouvrir » sous le profil voulu.', 'Toucher « Plein écran ».', 'Dans les réglages de l’appareil, empêcher la mise en veille : depuis l’adresse sécurisée (écran Téléphone), la page le fait elle-même.', 'Sur Android, épingler l’application ; sur iPad, choisir « Accès guidé ».', 'Baisser la luminosité : l’écran marque moins et la batterie s’use moins.'];

/** Écrans muraux : choisir un profil, et ce qu'il montre (ecrans/12-kiosque.md § 1, § 3 et § 6). */
export default function Kiosques() {
  const r = useSujet('registre'), { valeur, changer } = usePreference<Gardes>('kiosque', AUCUN, false), [message, setMessage] = useState<string | null>(null);
  const mettre = (nom: NomProfil, x: Partial<Profil>) => { setMessage(null); void changer((g) => ({ ...g, [nom]: { ...profil(g, nom), ...x } })).then(setMessage); };
  return (
    <>
      <Entete titre="Écrans muraux" phrase="Une vieille tablette ou un vieux téléphone suffit." />
      {message && <p className="petit defaut" role="alert">{message}</p>}
      <div className="grille">
        {!valeur || !r ? <div className="g-12"><Silhouette hauteur={420} /></div> : NOMS.map((n) => <div key={n} className="g-4"><Un nom={n} p={profil(valeur, n)} r={r} mettre={(x) => mettre(n, x)} /></div>)}
        <div className="g-12"><Carte titre="Poser un écran"><ol className="etapes-k">{POSER.map((t) => <li key={t}>{t}</li>)}</ol></Carte></div>
      </div>
    </>
  );
}

function Un({ nom, p, r, mettre }: { nom: NomProfil; p: Profil; r: Registre; mettre: (x: Partial<Profil>) => void }) {
  const pieces = r.zones.filter((z) => !z.exterieur), heureDe = (cle: 'de' | 'a', libelle: string) => <label className="champ-k"><span>{libelle}</span><input className="saisie" type="time" required value={p.penombre[cle]} onChange={(e) => { if (e.target.value) mettre({ penombre: { ...p.penombre, [cle]: e.target.value } }); }} /></label>;
  const placer = (i: number, q: Quoi) => { const l = [...p.pied], j = l.indexOf(q); if (j >= 0) l[j] = l[i]; l[i] = q; mettre({ pied: l }); };
  return (
    <Carte titre={p.nom} plus={<Lien className="btn pousse" vers={`/kiosque/${nom}`}><Icone nom="monitor" />Ouvrir</Lien>}>
      <p className="petit att" style={{ margin: '0 0 14px' }}>{DIT[nom]}</p>
      <div className="champs-k">
        {nom === 'chambre' && <label className="champ-k large"><span>Pièce</span><select className="saisie" value={p.lieu ?? ''} onChange={(e) => mettre({ lieu: e.target.value })}>{pieces.map((z) => <option key={z.id} value={z.id}>{z.court}</option>)}</select></label>}
        {p.pied.map((q, i) => <label key={i} className="champ-k"><span>Case {i + 1}</span><select className="saisie" value={q} onChange={(e) => placer(i, e.target.value as Quoi)}>{(Object.keys(CASES) as Quoi[]).filter((k) => nom === 'chambre' || (k !== 'lampe' && k !== 'clim')).map((k) => <option key={k} value={k}>{CASES[k]}</option>)}</select></label>)}
        {heureDe('de', 'Pénombre de')}{heureDe('a', 'à')}
      </div>
      <div className="liste" style={{ marginTop: 12 }}><div className="rang paire"><span className="col" style={{ gap: 0 }}><span>Commandes</span><span className="petit att">Sans elles, l’écran se regarde seulement.</span></span><Interrupteur marche={p.commandes} libelle={`Commandes, ${p.nom}`} surChoix={(v) => mettre({ commandes: v })} /></div></div>
    </Carte>
  );
}
