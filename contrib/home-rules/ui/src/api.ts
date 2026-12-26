// Client de l'API du service (même origine : la page est servie par le service).

import type {
  Besoin,
  Contenu,
  EtatAut,
  EvenementSocle,
  Execution,
  ExportSocle,
  ExplicationSocle,
  Lieux,
  ListeAut,
  Objet,
  ProgrammeLm,
  RegistreSocle,
  ReleveSocle,
  ResultatEcriture,
  ResultatRejeu,
  ResultatSimulation,
  ResultatTest,
  Sante,
  Version,
  EtatPlanificateur,
  NoteQualite,
  OmbrePlan,
  PlanEnergie,
  PrevisionPlan,
} from './types';

export class ErreurApi extends Error {
  statut: number;
  details: any;
  constructor(statut: number, message: string, details?: any) {
    super(message);
    this.statut = statut;
    this.details = details;
  }
}

async function appel<T>(methode: string, chemin: string, corps?: unknown): Promise<T> {
  let r: Response;
  try {
    r = await fetch(chemin, {
      method: methode,
      headers: corps !== undefined ? { 'content-type': 'application/json' } : undefined,
      body: corps !== undefined ? JSON.stringify(corps) : undefined,
      cache: 'no-store',
    });
  } catch (e) {
    throw new ErreurApi(0, `service injoignable (${(e as Error).message})`);
  }
  const texte = await r.text();
  let v: any = null;
  try {
    v = texte ? JSON.parse(texte) : null;
  } catch {
    v = texte;
  }
  if (!r.ok) {
    const message = (v && typeof v === 'object' && v.erreur) || `HTTP ${r.status}${typeof v === 'string' && v ? ` : ${v}` : ''}`;
    throw new ErreurApi(r.status, message, v && typeof v === 'object' ? v.details : undefined);
  }
  return v as T;
}

const enc = encodeURIComponent;

/** Filtre des routes du socle (listes séparées par des virgules). */
type FiltreSocle = { objet?: string; points?: string; etiquettes?: string };
const requete = (q: Record<string, string | undefined>) => {
  const p = new URLSearchParams();
  for (const [k, v] of Object.entries(q)) if (v) p.set(k, v);
  const t = p.toString();
  return t ? `?${t}` : '';
};

export const api = {
  sante: () => appel<Sante>('GET', '/api/sante'),
  objets: () => appel<Objet[]>('GET', '/api/objets'),
  besoins: () => appel<Besoin[]>('GET', '/api/besoins'),
  lieux: () => appel<Lieux>('GET', '/api/lieux'),
  ecrireLieux: (l: Lieux) => appel<Lieux>('PUT', '/api/lieux', l),
  automatismes: () => appel<ListeAut>('GET', '/api/automatismes'),
  lire: (id: string) => appel<Contenu>('GET', `/api/automatismes/${enc(id)}`),
  creer: (c: Contenu) => appel<ResultatEcriture>('POST', '/api/automatismes', c),
  ecrire: (id: string, c: Contenu) => appel<ResultatEcriture>('PUT', `/api/automatismes/${enc(id)}`, c),
  supprimer: (id: string) => appel<{ id: string; supprime: boolean }>('DELETE', `/api/automatismes/${enc(id)}`),
  changerEtat: (id: string, etat: EtatAut) =>
    appel<ResultatEcriture>('POST', `/api/automatismes/${enc(id)}/etat`, { etat }),
  /** Programme Logic-Mesh tel qu'il tourne (409 s'il n'est pas chargé). */
  direct: (id: string) => appel<ProgrammeLm>('GET', `/api/automatismes/${enc(id)}/direct`),
  versions: (id: string) => appel<Version[]>('GET', `/api/automatismes/${enc(id)}/versions`),
  version: (id: string, v: number) => appel<Contenu>('GET', `/api/automatismes/${enc(id)}/versions/${v}`),
  restaurer: (id: string, v: number) =>
    appel<ResultatEcriture>('POST', `/api/automatismes/${enc(id)}/restaurer`, { version: v }),
  tester: (c: Contenu) => appel<{ tests: ResultatTest[]; echecs: number }>('POST', '/api/tester', c),
  simuler: (contenu: Contenu, declencheur?: unknown, entree?: unknown) =>
    appel<ResultatSimulation>('POST', '/api/simuler', { contenu, declencheur, entree }),
  /** Rejeu d'un graphe ou d'un programme (enregistré : `id` ; sinon `contenu`) sur les `jours` derniers jours. */
  rejeu: (p: { id?: string; contenu?: Contenu; jours?: number }) => appel<ResultatRejeu>('POST', '/api/rejeu', p),
  relire: () => appel<{ automatismes: number; erreurs: { fichier: string; erreur: string }[] }>('POST', '/api/relire'),
  socleRegistre: (f: FiltreSocle = {}) => appel<RegistreSocle>('GET', `/api/v1/socle/registre${requete(f)}`),
  socleValeurs: (f: FiltreSocle = {}) => appel<ReleveSocle>('GET', `/api/v1/socle/valeurs${requete(f)}`),
  /** Événements d'un appareil sur `[debut, fin[` (ms Unix), du plus récent au plus ancien. */
  socleEvenements: (p: { appareil: string; debut: number; fin: number; limite?: number }) =>
    appel<{ evenements: EvenementSocle[] }>(
      'GET',
      `/api/v1/socle/evenements${requete({
        appareil: p.appareil,
        debut: String(p.debut),
        fin: String(p.fin),
        limite: String(p.limite ?? 2000),
      })}`,
    ),
  /** Changements de tous les services sur `[debut, fin[` (ms Unix), du plus récent au plus ancien. */
  socleChangements: (p: { debut: number; fin: number; limite?: number }) =>
    appel<{ evenements: EvenementSocle[] }>(
      'GET',
      `/api/v1/socle/evenements${requete({
        types: 'changement',
        debut: String(p.debut),
        fin: String(p.fin),
        limite: String(p.limite ?? 5000),
      })}`,
    ),
  /** Séries d'historique (daly-bms-server) des points d'un objet sur `[debut, fin[`, au pas `pas_s`. */
  socleExport: (p: { objet: string; debut: number; fin: number; pas_s: number }) =>
    appel<ExportSocle>(
      'GET',
      `/api/v1/socle/export${requete({ objet: p.objet, debut: String(p.debut), fin: String(p.fin), pas_s: String(p.pas_s) })}`,
    ),
  /** Traces de décision d'un appareil autour d'un instant, et contexte à cet instant. */
  socleTraces: (p: { appareil: string; instant: number }) =>
    appel<ExplicationSocle>(
      'GET',
      `/api/v1/socle/traces${requete({ appareil: p.appareil, instant: String(p.instant) })}`,
    ),
  /** Planificateur (relayé) : état, prévision contre réel, notes, plan en ombre, comptes rendus. */
  planEtat: () => appel<EtatPlanificateur>('GET', '/api/v1/plan/etat'),
  planPrevision: (passeH: number) => appel<PrevisionPlan>('GET', `/api/v1/plan/prevision?passe_h=${passeH}`),
  planQualite: (jours: number) => appel<{ notes: NoteQualite[]; noms: Record<string, string> }>('GET', `/api/v1/plan/qualite?jours=${jours}`),
  planEnergie: () => appel<PlanEnergie>('GET', '/api/v1/plan/energie'),
  planOmbre: (jours: number) => appel<OmbrePlan>('GET', `/api/v1/plan/ombre?jours=${jours}`),
  journal: (p: { automatisme?: string; limite?: number; details?: boolean }) => {
    const q = new URLSearchParams();
    if (p.automatisme) q.set('automatisme', p.automatisme);
    if (p.limite) q.set('limite', String(p.limite));
    if (p.details) q.set('details', 'true');
    return appel<Execution[]>('GET', `/api/journal?${q}`);
  },
};
