/**
 * Commandes côté page : ce que montre une tuile entre le geste et la réponse de l'appareil.
 * Fichier de référence éprouvé : à copier dans `contrib/maison/ui/src/commande.ts`.
 *
 * - un état par couple objet/clé, partagé par toutes les tuiles du même appareil ;
 * - `envoyer` : « demande » tout de suite, puis « repos » (confirmée) ou « echec », d'après les `Suivi` du flux ;
 * - `regrouper(ms)` : plusieurs gestes rapprochés ne donnent qu'une commande (consigne d'une clim, curseur au clavier) ;
 * - liaison coupée : rien ne part, rien n'est mis en file ;
 * - `finie` : attend l'issue d'une commande envoyée (« Tout éteindre »).
 */
import type { Suivi } from './types';

export type EtatCommande =
  | { etape: 'repos' }
  | { etape: 'demande'; voulu: unknown; id_client: string }
  | { etape: 'echec'; voulu: unknown; message: string };
export const REPOS: EtatCommande = { etape: 'repos' };

export interface Lien { etat: string; surCommande: (f: (s: Suivi) => void) => () => void }
export interface OutilsCommande {
  poster: (corps: unknown) => Promise<{ status: number; json: () => Promise<{ erreur?: string }> }>;
  apres: (ms: number, f: () => void) => unknown;
  annuler: (id: unknown) => void;
  hasard: () => string;
}
const NAVIGATEUR: OutilsCommande = {
  poster: (corps) => fetch('/api/v1/maison/commande', { method: 'POST', headers: { 'Content-Type': 'application/json', 'X-Santuario': '1' }, body: JSON.stringify(corps) }),
  apres: (ms, f) => setTimeout(f, ms),
  annuler: (id) => clearTimeout(id as number),
  // `crypto.randomUUID` n'existe pas sur une page `http://` du réseau local.
  hasard: () => Math.random().toString(36).slice(2, 12),
};
const SANS_NOUVELLE_MS = 45000, OUBLI_MS = 30000;
type Entree = { etat: EtatCommande; minuterie: unknown };

export class Commandes {
  private entrees = new Map<string, Entree>();
  private ecouteurs = new Map<string, Set<() => void>>();
  private groupes = new Map<string, { valeur: unknown; minuterie: unknown }>();

  /** Issue d'une commande de cette page, pour l'annonce faite au lecteur d'écran. */
  surFin: ((s: Suivi) => void) | null = null;

  constructor(private lien: Lien, private o: OutilsCommande = NAVIGATEUR) {
    lien.surCommande((s) => {
      const k = `${s.objet}/${s.cle}`, e = this.entrees.get(k)?.etat;
      if (e?.etape !== 'demande' || e.id_client !== s.id_client) return; // autre écran, ou demande remplacée
      // Un autre écran a commandé le même appareil : c'est sa demande qui compte.
      const cedee = s.message === 'remplacée';
      if (s.etat !== 'envoyee' && !cedee) this.surFin?.(s);
      if (s.etat === 'confirmee' || cedee) this.poser(k, REPOS);
      else if (s.etat === 'refusee') this.echouer(k, e.voulu, s.message ?? 'L’appareil a refusé.');
      else if (s.etat === 'sans_confirmation') this.echouer(k, e.voulu, s.message ?? 'Pas de réponse');
    });
  }

  etat(objet: string, cle: string): EtatCommande { return this.entrees.get(`${objet}/${cle}`)?.etat ?? REPOS; }
  ecouter(objet: string, cle: string, f: () => void): () => void {
    const k = `${objet}/${cle}`, l = this.ecouteurs.get(k) ?? new Set();
    l.add(f); this.ecouteurs.set(k, l);
    return () => { l.delete(f); };
  }

  async envoyer(objet: string, cle: string, valeur: unknown): Promise<void> {
    const k = `${objet}/${cle}`, avant = this.etat(objet, cle);
    if (avant.etape === 'demande' && avant.id_client && JSON.stringify(avant.voulu) === JSON.stringify(valeur)) return; // double geste
    if (this.lien.etat !== 'direct') { this.echouer(k, valeur, 'Liaison coupée : rien n’a été envoyé.'); return; }
    // Un nouveau geste sur l'appareil efface l'échec d'un ancien, sur quelque réglage que ce soit.
    for (const [x, e] of [...this.entrees]) if (x !== k && x.startsWith(`${objet}/`) && e.etat.etape === 'echec') this.poser(x, REPOS);
    const id_client = this.o.hasard(), encore = () => { const e = this.etat(objet, cle); return e.etape === 'demande' && e.id_client === id_client; };
    this.poser(k, { etape: 'demande', voulu: valeur, id_client }, SANS_NOUVELLE_MS, () => this.echouer(k, valeur, 'Résultat inconnu.'));
    try {
      const r = await this.o.poster({ objet, cle, valeur, id_client });
      if (r.status === 202) return; // la suite arrive par le flux, parfois avant cette réponse
      const message = (await r.json().catch(() => ({ erreur: undefined }))).erreur ?? `Refusé (${r.status}).`;
      if (encore()) this.echouer(k, valeur, message);
    } catch {
      if (encore()) this.echouer(k, valeur, 'Le service ne répond pas.');
    }
  }
  /** `true` si l'appareil a obéi (ou n'avait rien en cours), `false` après un échec. */
  finie(objet: string, cle: string): Promise<boolean> {
    return new Promise((ok) => {
      const voir = () => { const e = this.etat(objet, cle); if (e.etape === 'demande') return; fin(); ok(e.etape === 'repos'); };
      const fin = this.ecouter(objet, cle, voir);
      voir();
    });
  }
  reessayer(objet: string, cle: string) { const e = this.etat(objet, cle); if (e.etape === 'echec') { this.poser(`${objet}/${cle}`, REPOS); void this.envoyer(objet, cle, e.voulu); } }

  /** Garde la dernière valeur (ou réunit les champs d'un objet) et n'envoie qu'après `ms` sans nouveau geste. Elle
   *  se montre tout de suite (« demande » sans identifiant). Un réglage encore en vol repart avec le nouveau : la
   *  preuve attendue porte ainsi sur tout ce que l'écran affiche. */
  regrouper(ms: number, objet: string, cle: string, valeur: unknown) {
    const k = `${objet}/${cle}`, g = this.groupes.get(k), vol = this.etat(objet, cle), base = g ? g.valeur : vol.etape === 'demande' ? vol.voulu : null, objets = (x: unknown): x is object => typeof x === 'object' && x !== null;
    if (g) this.o.annuler(g.minuterie);
    const v = objets(base) && objets(valeur) ? { ...base, ...valeur } : valeur;
    this.poser(k, { etape: 'demande', voulu: v, id_client: '' });
    this.groupes.set(k, { valeur: v, minuterie: this.o.apres(ms, () => { this.groupes.delete(k); void this.envoyer(objet, cle, v); }) });
  }

  private echouer(k: string, voulu: unknown, message: string) { this.poser(k, { etape: 'echec', voulu, message }, OUBLI_MS, () => this.poser(k, REPOS)); }
  private poser(k: string, etat: EtatCommande, ms = 0, ensuite?: () => void) {
    this.o.annuler(this.entrees.get(k)?.minuterie);
    this.entrees.set(k, { etat, minuterie: ensuite ? this.o.apres(ms, ensuite) : null });
    this.ecouteurs.get(k)?.forEach((f) => f());
  }
}
