import type { ComponentType } from 'react';
import { Feuille } from '../composants/Feuille';
import { Silhouette } from '../composants/Silhouette';
import { Vide } from '../composants/Vide';
import { useMaintenant, usePoints, useSujet } from '../crochets';
import { ABSENT, heure } from '../format';
import { couleurLampe, estDate, LUS, presenter } from '../presenter';
import { Lien, remplacer, useRoute } from '../routes';
import type { Genre, Objet, Registre } from '../types';
import { Bouton, Climat, Mesure, Mouvement, Presence } from './appareil/Capteurs';
import { Clim } from './appareil/Clim';
import { Plis } from './appareil/Communs';
import { Eau } from './appareil/Eau';
import { Enceinte } from './appareil/Enceinte';
import { Lampe } from './appareil/Lampe';
import { Prise } from './appareil/Prise';

type Corps = ComponentType<{ o: Objet; joignable: boolean }>;
const CORPS: Partial<Record<Genre, Corps>> = { lampe: Lampe, prise: Prise, clim: Clim, enceinte: Enceinte, eau: Eau, presence: Presence, climat: Climat, mouvement: Mouvement, bouton: Bouton };

/** Feuille d'un appareil, ouverte par l'adresse (`?appareil=`) sur n'importe quel écran (ecrans/06-appareils.md § 2). */
export default function FeuilleAppareil({ id }: { id: string }) {
  const r = useSujet('registre'), { chemin, parametres } = useRoute(), o = r?.objets.find((x) => x.id === id);
  const fermer = () => { const q = new URLSearchParams(parametres); q.delete('appareil'); const s = q.toString(); remplacer(chemin + (s ? `?${s}` : '')); };
  if (!r) return null;
  if (!o) return <Feuille titre="Appareil" surFermeture={fermer}><Vide texte="Cet appareil n’est plus dans la maison." action={<Lien className="btn" vers={chemin}>Fermer</Lien>} /></Feuille>;
  return <Contenu o={o} r={r} fermer={fermer} />;
}

export function lieuDe(o: Objet, r: Registre): string {
  const z = r.zones.find((x) => x.id === o.lieu), e = z && r.etages.find((x) => x.id === z.etage);
  return !z ? '' : z.exterieur || !e ? z.nom : `${e.nom}, ${z.nom}`;
}
const DEPUIS: Partial<Record<Genre, [oui: string, non: string]>> = { lampe: ['allumée', 'éteinte'], prise: ['en marche', 'coupée'] };

function Contenu({ o, r, fermer }: { o: Objet; r: Registre; fermer: () => void }) {
  const lire = usePoints(o.id, o.points.map((p) => p.cle)), maintenant = useMaintenant(10000), v = LUS[o.genre].map(lire).find((x) => x !== undefined), arrive = o.points.some((p) => lire(p.cle));
  const p = presenter(o, lire, maintenant), mots = DEPUIS[o.genre], Corps = CORPS[o.genre] ?? Mesure;
  const etat = !arrive && o.points.length ? '' : v?.d && mots && typeof v.v === 'boolean' && v.q !== 'perimee' ? `${mots[v.v ? 0 : 1]}${estDate(o) ? ` depuis ${heure(v.ts, maintenant)}` : ''}` : p.etat === ABSENT ? '' : minuscule(p.etat);
  return (
    <Feuille icone={p.icone} lueur={o.genre === 'lampe' && p.classes.includes('marche') ? `rgb(${couleurLampe(lire) ?? 'var(--m-lueur)'})` : undefined} titre={o.court} sous={[lieuDe(o, r), etat].filter(Boolean).join(' · ')} surFermeture={fermer}>
      {!o.points.length ? <Vide icone="cloud-off" texte="Cet appareil est inscrit, mais il n’a encore rien envoyé." /> : arrive ? <Corps o={o} joignable={!!v?.d} /> : <Silhouette hauteur={260} />}
      <Plis o={o} />
    </Feuille>
  );
}
const minuscule = (t: string) => (/^[A-ZÉÀ][a-zé]/.test(t) ? t[0].toLowerCase() + t.slice(1) : t);
