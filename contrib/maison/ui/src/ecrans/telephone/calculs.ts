/** Page Téléphone : ce que cet appareil sait faire, et les étapes qui lui conviennent. */
export type Genre = 'iphone' | 'android' | 'ordinateur';
export const GENRES = [['iphone', 'iPhone'], ['android', 'Android'], ['ordinateur', 'Ordinateur']] as const;

/** Un iPad récent se présente comme un Mac : seul l'écran tactile les distingue. */
export function genreDe(navigateur: string, doigts: number): Genre {
  if (/iPhone|iPad|iPod/.test(navigateur) || (/Macintosh/.test(navigateur) && doigts > 1)) return 'iphone';
  return /Android/.test(navigateur) ? 'android' : 'ordinateur';
}

export type EtatAvis = 'adresse' | 'application' | 'absent' | 'refus' | 'non' | 'oui';
/** Une seule raison à la fois, la première à régler. */
export function etatAvis(x: { sur: boolean; possible: boolean; genre: Genre; installee: boolean; permission: string; abonne: boolean }): EtatAvis {
  if (!x.sur) return 'adresse';
  if (!x.possible) return x.genre === 'iphone' && !x.installee ? 'application' : 'absent';
  if (x.permission === 'denied') return 'refus';
  return x.abonne && x.permission === 'granted' ? 'oui' : 'non';
}
export const RAISON: Record<Exclude<EtatAvis, 'non' | 'oui'>, string> = {
  adresse: 'Elles demandent l’adresse sécurisée.',
  application: 'Sur iPhone, ouvrir Maison depuis son icône de l’écran d’accueil, puis revenir ici.',
  absent: 'Ce navigateur ne les propose pas.',
  refus: 'Refusées dans ce navigateur : à permettre dans ses réglages, pour cette adresse.',
};

export const CERTIFICAT: Record<Genre, string[]> = {
  iphone: ['Dans Safari, toucher « Télécharger le certificat », puis « Autoriser ».', 'Réglages, « Profil téléchargé » : Installer.', 'Réglages, Général, Informations, Réglages des certificats : activer « Maison Santuario ».', 'Revenir ici et ouvrir l’adresse sécurisée.'],
  android: ['Toucher « Télécharger le certificat ».', 'Dans les réglages du téléphone, chercher « certificat CA » : « Installer quand même », puis choisir maison.crt.', 'Revenir ici et ouvrir l’adresse sécurisée. Android peut ensuite dire que le réseau est surveillé : c’est son avis habituel pour un certificat ajouté à la main.'],
  ordinateur: ['Télécharger le certificat, puis ouvrir le fichier.', '« Installer un certificat », « Utilisateur actuel », puis le magasin « Autorités de certification racines de confiance ».', 'Fermer le navigateur, revenir ici et ouvrir l’adresse sécurisée.'],
};
export const INSTALLER: Record<Genre, string> = {
  iphone: 'Dans Safari : Partager, puis « Sur l’écran d’accueil ».',
  android: 'Dans Chrome : menu ⋮, puis « Installer l’application » ou « Ajouter à l’écran d’accueil ».',
  ordinateur: 'Dans Edge ou Chrome : l’icône d’installation, à droite de l’adresse.',
};
/** Clé écrite en base64url. */
export function octets(cle: string): Uint8Array<ArrayBuffer> {
  const t = atob(cle.replace(/-/g, '+').replace(/_/g, '/')), o = new Uint8Array(new ArrayBuffer(t.length));
  for (let i = 0; i < t.length; i++) o[i] = t.charCodeAt(i);
  return o;
}
