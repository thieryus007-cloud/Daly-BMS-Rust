/**
 * Client du flux direct : une seule connexion pour toute l'interface, dont les sujets suivent
 * les écrans affichés. Fichier de référence éprouvé : à copier dans `contrib/maison/ui/src/direct.ts`.
 *
 * - `suivre(sujet)` à l'affichage d'un écran, la fonction rendue à sa fermeture ;
 * - `lire(sujet)` / `point(id)` : dernière valeur connue, même référence tant que rien ne change
 *   (condition de `useSyncExternalStore`) ;
 * - onglet caché 60 s : connexion fermée ; rouverte dès qu'il redevient visible ;
 * - page quittée : connexion fermée aussitôt, car le navigateur la garde en mémoire pour le retour en arrière, et
 *   six connexions gardées bloquent toutes les suivantes ;
 * - `etat` : « direct », ou « coupe » depuis `depuis` ; les dernières valeurs restent lisibles.
 */
import type { Bonjour, Enveloppe, Sujet, Sujets, Suivi, Valeur } from './types';

type Ecouteur = () => void;
export type EtatLien = 'connexion' | 'direct' | 'coupe';

export interface Outils {
  creer: (url: string) => EventSource;
  envoyer: (url: string, corps: unknown) => Promise<{ status: number }>;
  apres: (ms: number, f: () => void) => unknown;
  annuler: (id: unknown) => void;
  maintenant: () => number;
}
const NAVIGATEUR: Outils = {
  creer: (url) => new EventSource(url),
  envoyer: (url, corps) => fetch(url, { method: 'POST', headers: { 'Content-Type': 'application/json', 'X-Santuario': '1' }, body: JSON.stringify(corps) }),
  apres: (ms, f) => setTimeout(f, ms),
  annuler: (id) => clearTimeout(id as number),
  maintenant: () => Date.now(),
};
const ATTENTES_MS = [1000, 2000, 5000, 15000];

export class Direct {
  etat: EtatLien = 'connexion';
  depuis: number;
  version: string | null = null;
  versionChangee = false;
  /** Le service accepte les commandes. */
  commandes = false;
  /** Écart entre l'horloge du Pi5 et celle de cet écran : `Date.now() + decalage` = heure du Pi5. */
  decalage = 0;

  private docs: { [S in Sujet]?: Sujets[S] } = {};
  private valeurs: Record<string, Valeur> = {};
  private voulus = new Map<Sujet, number>();
  private demandes = '';
  private es: EventSource | null = null;
  private id: number | null = null;
  private essais = 0;
  private reprise: unknown = null;
  private accord: unknown = null;
  private veille: unknown = null;
  private ecouteurs = new Map<string, Set<Ecouteur>>();
  private suivis = new Set<(s: Suivi) => void>();

  constructor(private base = '/api/v1/maison', private o: Outils = NAVIGATEUR) { this.depuis = o.maintenant(); }

  // ── Lecture ───────────────────────────────────────────────────────────────────────────
  lire<S extends Sujet>(s: S): Sujets[S] | undefined { return s === 'points' ? (this.valeurs as Sujets[S]) : this.docs[s]; }
  point(id: string): Valeur | undefined { return this.valeurs[id]; }

  /** Clé : un sujet, « p:<point> » ou « etat ». Rend la fonction de désabonnement. */
  ecouter(cle: string, f: Ecouteur): Ecouteur {
    const l = this.ecouteurs.get(cle) ?? new Set();
    l.add(f); this.ecouteurs.set(cle, l);
    return () => { l.delete(f); };
  }
  surCommande(f: (s: Suivi) => void): Ecouteur { this.suivis.add(f); return () => { this.suivis.delete(f); }; }

  // ── Sujets affichés ───────────────────────────────────────────────────────────────────
  suivre(...sujets: Sujet[]): Ecouteur {
    for (const s of sujets) this.voulus.set(s, (this.voulus.get(s) ?? 0) + 1);
    this.accorder(20);
    let rendu = false;
    return () => {
      if (rendu) return;
      rendu = true;
      for (const s of sujets) { const n = (this.voulus.get(s) ?? 1) - 1; if (n > 0) this.voulus.set(s, n); else this.voulus.delete(s); }
      this.accorder(2000); // un aller-retour entre deux écrans ne coupe rien
    };
  }
  private liste(): string { return [...this.voulus.keys()].sort().join(','); }

  /** Regroupe les changements d'un même rendu, puis accorde la connexion aux sujets voulus. */
  private accorder(ms: number) {
    this.o.annuler(this.accord);
    this.accord = this.o.apres(ms, () => {
      const l = this.liste();
      if (!this.es) { if (l && this.reprise === null) this.ouvrir(); return; }
      if (l && l !== this.demandes && this.id !== null) void this.demander(l);
    });
  }
  private async demander(l: string) {
    this.demandes = l;
    try {
      const r = await this.o.envoyer(`${this.base}/direct/${this.id}/sujets`, { sujets: l });
      if (r.status === 404) this.rouvrir(0); // le service a redémarré
    } catch { /* la coupure se voit sur le flux lui-même */ }
  }

  // ── Connexion ─────────────────────────────────────────────────────────────────────────
  private ouvrir() {
    this.fermer();
    this.demandes = this.liste();
    const es = this.o.creer(`${this.base}/direct?sujets=${this.demandes}`);
    this.es = es;
    const lire = (e: Event) => JSON.parse((e as MessageEvent<string>).data);
    es.addEventListener('bonjour', (e) => {
      const b: Bonjour = lire(e);
      this.id = b.id; this.essais = 0; this.decalage = b.ts - this.o.maintenant();
      if (this.version && this.version !== b.version) this.versionChangee = true;
      this.version = b.version; this.commandes = b.commandes;
      this.changer('direct');
      const l = this.liste(); // le navigateur s'est reconnecté seul avec l'ancienne adresse
      if (l && l !== this.demandes) void this.demander(l);
    });
    es.addEventListener('instantane', (e) => this.instantane(lire(e)));
    es.addEventListener('delta', (e) => this.delta(lire(e)));
    es.addEventListener('commande', (e) => { const s: Suivi = lire(e); this.suivis.forEach((f) => f(s)); });
    es.onerror = () => {
      this.id = null; this.changer('coupe');
      this.rouvrir(ATTENTES_MS[Math.min(this.essais++, ATTENTES_MS.length - 1)]);
    };
  }
  private rouvrir(ms: number) {
    this.fermer();
    this.o.annuler(this.reprise);
    this.reprise = this.o.apres(ms, () => { this.reprise = null; if (this.voulus.size) this.ouvrir(); });
  }
  private fermer() { this.es?.close(); this.es = null; this.id = null; }

  /** À relier à `document.visibilitychange`. */
  visible(v: boolean) {
    this.o.annuler(this.veille);
    if (!v) { this.veille = this.o.apres(60000, () => { this.o.annuler(this.reprise); this.reprise = null; this.fermer(); this.changer('coupe'); }); return; }
    if (!this.es) { this.essais = 0; this.rouvrir(0); }
  }

  /** À relier à `pagehide` ; `visible(true)` la rouvre si la page revient. */
  quitter() { this.o.annuler(this.veille); this.o.annuler(this.reprise); this.reprise = null; this.fermer(); }

  // ── Réception ─────────────────────────────────────────────────────────────────────────
  private instantane(m: Enveloppe) {
    if (m.sujet === 'points') {
      const avant = this.valeurs;
      this.valeurs = m.donnees as Record<string, Valeur>;
      for (const k of new Set([...Object.keys(avant), ...Object.keys(this.valeurs)])) this.prevenir(`p:${k}`);
    } else {
      (this.docs as Record<string, unknown>)[m.sujet] = m.donnees;
    }
    this.prevenir(m.sujet);
  }
  private delta(m: { ts: number; donnees: Record<string, Valeur | null> }) {
    this.decalage = m.ts - this.o.maintenant();
    const v = { ...this.valeurs };
    for (const [k, x] of Object.entries(m.donnees)) { if (x === null) delete v[k]; else v[k] = x; }
    this.valeurs = v;
    for (const k of Object.keys(m.donnees)) this.prevenir(`p:${k}`);
    this.prevenir('points');
  }
  private changer(e: EtatLien) {
    if (e === this.etat) return;
    this.etat = e; this.depuis = this.o.maintenant(); this.prevenir('etat');
  }
  private prevenir(cle: string) { this.ecouteurs.get(cle)?.forEach((f) => f()); }
}
