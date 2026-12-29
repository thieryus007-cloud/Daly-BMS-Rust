import { lazy, Suspense, useState } from 'react';
import { commandes, useActives, useCommande, useMaintenant, useObjet, usePoints } from '../crochets';
import { pourcent } from '../format';
import { couleurLampe, LUS, permis, presenter } from '../presenter';
import { useRoute } from '../routes';
import type { Objet } from '../types';
import { Glisse } from './Glisse';
import { Icone } from './Icone';
import { Interrupteur } from './Interrupteur';
import { TuileVue } from './TuileVue';

/** Chargée au premier besoin : l'Accueil n'en a presque jamais l'usage. */
const Fenetre = lazy(() => import('./Fenetre').then((m) => ({ default: m.Fenetre })));

/** Adresse de la feuille d'un appareil, d'un automatisme ou de ses réglages : une seule est ouverte à la fois. */
export function useVersFeuille(): (id: string, feuille?: 'appareil' | 'reglages' | 'automatisme') => string {
  const { chemin, parametres } = useRoute();
  return (id, feuille = 'appareil') => { const q = new URLSearchParams(parametres); ['appareil', 'reglages', 'automatisme'].forEach((x) => q.delete(x)); q.set(feuille, id); return `${chemin}?${q}`; };
}

/** Marche et arrêt d'un appareil ; le lave-linge en plein cycle demande d'abord. */
export function useBascule(o: Objet, watts: number | null): { basculer: (v: boolean) => void; fenetre: JSX.Element | null } {
  const [, envoyer] = useCommande(o.id, 'on'), [demande, setDemande] = useState(false);
  const basculer = (v: boolean) => { if (!v && o.id === 'matter:3' && (watts ?? 0) >= 10) setDemande(true); else envoyer(v); };
  const fenetre = demande ? <Suspense fallback={null}><Fenetre titre="Couper le lave-linge ?" texte={`Le lave-linge tourne (${Math.round(watts ?? 0)} W). Couper le courant l’arrête.`} action="Couper" sinon="Laisser tourner" danger surAction={() => envoyer(false)} surFermeture={() => setDemande(false)} /></Suspense> : null;
  return { basculer, fenetre };
}

/** Enceinte : lire ou mettre en pause ce qui est déjà choisi ; sans titre, rien à lancer d'ici. */
function Lire({ o }: { o: Objet }) {
  const lire = usePoints(o.id, LUS.enceinte), actives = useActives(), [c, envoyer] = useCommande(o.id, 'lecture'), joue = c.etape === 'demande' ? c.voulu === true : lire('lecture')?.v === true;
  if (actives === 'non' || !lire('titre')?.v || lire('etat')?.v === 'absente') return null;
  return <button type="button" className="btn rond petit-rond" aria-label={joue ? 'Mettre la musique en pause' : 'Lire la musique'} disabled={actives === 'coupe'} onClick={() => envoyer(!joue)}><Icone nom={joue ? 'pause' : 'play'} /></button>;
}

interface Proprietes { objet: string; taille?: 'large'; automatique?: boolean; nom?: string }
/** Tuile d'un appareil : tout vient du registre, de ses points et de la commande en cours. */
export function Tuile({ objet, ...reste }: Proprietes) {
  const o = useObjet(objet);
  return o ? <Vue o={o} {...reste} /> : null;
}
function Vue({ o, taille, automatique, nom }: Omit<Proprietes, 'objet'> & { o: Objet }) {
  const lire = usePoints(o.id, LUS[o.genre]), maintenant = useMaintenant(10000), actives = useActives(), vers = useVersFeuille();
  const [marche] = useCommande(o.id, 'on'), [niveau, regler] = useCommande(o.id, 'brightness_pct'), [glisse, setGlisse] = useState<number | null>(null);
  const c = { actives, marche, niveau, automatique }, p = presenter(o, lire, maintenant, c), a = permis(o, lire, c), w = lire('power_w')?.v, { basculer, fenetre } = useBascule(o, typeof w === 'number' ? w : null);
  if (glisse !== null) p.etat = pourcent(glisse);
  if (nom) p.nom = nom;
  const inter = a && <Interrupteur marche={a.marche} libelle={o.court} desactive={a.desactive} surChoix={basculer} />;
  const encore = a?.reessayer && <button type="button" className="btn encore" aria-label={`${o.court} : réessayer`} onClick={() => commandes.reessayer(o.id, a.reessayer!)}><Icone nom="refresh-cw" /><span>Réessayer</span></button>;
  const curseur = taille === 'large' && a && a.niveau !== null && (
    <Glisse valeur={a.niveau} libelle={`${o.court}, luminosité`} dire={(v) => `${Math.round(v)} pour cent`} desactive={a.desactive} couleur={a.niveau || glisse !== null ? `rgb(${couleurLampe(lire) ?? 'var(--m-lueur)'})` : undefined} surChoix={regler} surGlisse={setGlisse} />
  );
  return (
    <>
      <TuileVue p={p} vers={vers(o.id)} action={o.genre === 'enceinte' ? <Lire o={o} /> : encore || (curseur ? <span /> : inter || undefined)} bas={curseur ? <>{curseur}{inter}</> : undefined}
        pouce={a && !curseur ? { libelle: `${o.genre === 'lampe' ? (a.marche ? 'Éteindre' : 'Allumer') : a.marche ? 'Couper' : 'Mettre en marche'} ${o.court}`, surAppui: () => basculer(!a.marche), desactive: a.desactive } : undefined} />
      {fenetre}
    </>
  );
}
