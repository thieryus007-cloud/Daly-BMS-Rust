/** Un geste en mots : journal d'un appareil, annonces au lecteur d'écran. */
import { annoncer, commandes, direct } from './crochets';
import { nomCouleur } from './couleurs';
import { nombre } from './format';
import { direReglage, type Reglage } from './ecrans/appareil/reglages';
import type { Genre, Suivi } from './types';

/** « Allumée », « Luminosité 40 % », « Teinte 2 700 K » */
export function geste(genre: Genre, cle: string, valeur: unknown): string {
  const n = Number(valeur), lampe = genre === 'lampe';
  if (cle === 'on') return valeur === true ? (lampe ? 'Allumée' : 'Mise en marche') : lampe ? 'Éteinte' : 'Coupée';
  if (cle === 'relais') return valeur === true ? 'Mise en marche' : 'Coupure';
  if (cle === 'canal1_relais' || cle === 'canal2_relais') return `Voie ${cle[5]} ${valeur === true ? 'remise en marche' : 'coupée'}`;
  if (cle === 'brightness_pct') return `Luminosité ${nombre(n)} %`;
  if (cle === 'color_temp_k') return `Teinte ${nombre(n)} K`;
  if (cle === 'couleur') { const c = valeur as { hue?: number; saturation?: number }; return `Couleur ${nomCouleur(c?.hue ?? null, c?.saturation ?? null) ?? 'pâle'}`; }
  if (cle === 'reglage') return direReglage((valeur ?? {}) as Reglage);
  if (cle === 'suspension') return valeur === 'none' ? 'Retour à l’automatique' : 'Automatique suspendu';
  if (cle === 'lecture') return valeur === true ? 'Lecture' : 'Pause';
  if (cle === 'piste') return valeur === 'suivant' ? 'Titre suivant' : 'Titre précédent';
  if (cle === 'acquitter') return 'Vue';
  if (cle === 'sommeil') return 'Mise en sommeil';
  if (cle === 'reveiller') return 'Réveillée';
  if (cle === 'jouer') return 'Musique lancée';
  if (cle === 'ensuite') return 'Ajoutée pour la suite';
  if (cle === 'ajouter') return 'Ajoutée à la file';
  if (cle === 'favori') return (valeur as { favori?: boolean })?.favori ? 'Mis dans les favoris' : 'Retiré des favoris';
  if (cle === 'position') return 'Position changée';
  if (cle === 'manuel') return (valeur as { mode?: string })?.mode === 'AUTO' ? 'Retour à l’automatique' : 'Mode manuel lancé';
  if (cle === 'mode') return 'Ordre de lecture changé';
  if (cle === 'restaurer') return 'Lecture d’avant remise';
  if (cle === 'aller') return 'Titre choisi dans la file';
  if (cle === 'retirer') return 'Titre retiré de la file';
  if (cle === 'deplacer') return 'Titre déplacé dans la file';
  if (cle === 'volume') return `Volume ${nombre(n)}`;
  if (cle === 'etat') return valeur === 'actif' ? 'Remis en service' : 'Mis en pause';
  if (cle.startsWith('consigne:')) return 'Réglage changé';
  return 'Commande envoyée';
}
const minuscule = (t: string) => t[0].toLowerCase() + t.slice(1);
/** « confirmée en 0,6 s », « refusée : appareil injoignable » */
export function issue(s: Pick<Suivi, 'etat' | 'message' | 'delai_ms'>): string {
  const t = s.message ? ` : ${minuscule(s.message)}` : '';
  if (s.etat === 'confirmee') return s.delai_ms === null ? 'confirmée' : `confirmée en ${nombre(s.delai_ms / 1000, 1)} s`;
  return s.etat === 'refusee' ? `refusée${t}` : s.etat === 'envoyee' ? 'en cours' : s.message === 'remplacée' ? 'remplacée par la suivante' : 'sans réponse';
}
export function demarrerAnnonces() {
  commandes.surFin = (s) => {
    const o = direct.lire('registre')?.objets.find((x) => x.id === s.objet);
    if (o) annoncer(s.etat === 'confirmee' ? `${o.court} : ${s.relu === null ? 'c’est fait' : minuscule(geste(o.genre, s.cle, s.relu))}.` : `${o.court} : ${s.message ?? 'pas de réponse'}`);
  };
}
