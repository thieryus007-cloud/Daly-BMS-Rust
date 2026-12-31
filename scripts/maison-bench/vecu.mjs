// Ce que la maison a noté : causes des allumages, contextes de décision, événements, alarmes et garage.

/** Automatisme qui commande une lampe, dans la maison : [automatisme, objet déclencheur, genre]. */
const CAUSES = { 2: ['bouton-chambre', 'matter:5', 'appui'], 7: ['presence-sdb2', 'matter:11', 'presence'], 18: ['presence-sdb3', 'matter:16', 'presence'], 26: ['veilleuse-nanoleaf', null, 'heure'] };
/** Évaluations toutes les cinq minutes : presque toutes sans effet, puis un réglage changé. */
const PERIODIQUES = {
  'chauffe-eau-programme': i => (i === 13 ? { declencheur: { type: 'consigne' }, note: 'consigne SOC minimum pour chauffer = 85 — API, 192.0.2.7, page' } : { declencheur: { type: 'programme' } }),
};
const DELAI = 400;

/** Garage : messages retenus par le courtier, tels qu'ils attendent dans la maison depuis le 15/07. */
export const RETENUS = [['santuario/remootio/garage/availability', 'offline'], ['santuario/remootio/bridge/availability', 'online'], ['santuario/remootio/garage/state', '{"state":"no sensor","ts":1784132169}']];

export function vecu(jeu, { allumages, commandes }) {
  const nombre = (q, k, d) => Number(q.searchParams.get(k) ?? d);
  /** Chaque allumage d'une lampe a sa ligne au journal, un peu avant lui ; les autres lampes s'allument à la main, et rien ne s'ajoute
   *  pendant l'essai : ce qui change alors vient des écrans. */
  const journal = q => {
    const a = nombre(q, 'debut', 0), b = nombre(q, 'fin', Infinity), seul = q.searchParams.get('automatisme'), l = [];
    for (const [no, [automatisme, objet, genre]] of Object.entries(CAUSES)) for (const { ts, valeur } of allumages(no)) {
      const t = ts - DELAI, declencheur = genre === 'appui' ? { type: 'evenement', geste: 'appui', objet_id: objet } : genre === 'heure' ? { type: 'heure', a: new Date(t).toTimeString().slice(0, 5) } : { type: 'etat', cle: 'occupied', valeur, objet_id: objet };
      if (t >= a && t <= b && ts <= jeu.ts) l.push({ id: l.length + 1, ts: t, automatisme, mode: 'actif', declencheur, actions: [{ objet: `matter:${no}`, action: valeur ? 'on' : 'off', decision: 'envoyee' }] });
    }
    for (const [automatisme, faire] of Object.entries(PERIODIQUES)) for (let i = 1; i <= 40; i++) { const e = faire(i), t = Math.floor(jeu.ts / 300000 - i) * 300000; if (t >= a && t <= b) l.push({ id: l.length + 1, ts: t, automatisme, mode: 'actif', actions: [], ...e }); }
    return l.filter(x => !seul || x.automatisme === seul).sort((x, y) => y.ts - x.ts).slice(0, nombre(q, 'limite', 50));
  };
  /** Contexte d'une décision, à l'âge qu'il avait à l'enregistrement ; avant lui, rien n'est gardé. */
  const traces = q => {
    const c = jeu.docs.traces?.[q.searchParams.get('appareil')], instant = nombre(q, 'instant', jeu.maintenant()), vide = { changement: null, commande: null, decision_home_rules: null, decision_regle: null, etat_regle: null, relecture: null };
    return { contexte: c ? Object.fromEntries(Object.entries(c).map(([k, e]) => [k, e && e.ts <= instant ? e : null])) : vide, traces: [] };
  };
  const evenements = q => {
    const types = q.searchParams.get('types')?.split(','), objet = q.searchParams.get('appareil');
    return { evenements: (jeu.docs.evenements?.evenements ?? []).filter(e => e.ts >= nombre(q, 'debut', 0) && e.ts <= nombre(q, 'fin', Infinity) && (!types || types.includes(e.type)) && (!objet || e.appareil === objet)).slice(0, nombre(q, 'limite', 100)) };
  };

  // ── Alarmes : ce que font « J’ai vu », « Plus tard » et « Réveiller » ──
  const alarmes = () => jeu.docs.alertes.alarmes, trouver = ({ regle, instance }) => alarmes().find(a => a.regle === regle && a.instance === instance);
  let silence = 0;
  const compter = () => {
    const l = alarmes(), n = f => l.filter(f).length, aTraiter = a => !a.acquittee && !a.sommeil && !a.masquee_par;
    Object.assign(jeu.docs.alertes.resume, { active_non_acquittee: n(a => a.active && !a.acquittee), active_acquittee: n(a => a.active && a.acquittee), revenue_non_acquittee: n(a => !a.active && !a.acquittee), en_sommeil: n(a => a.sommeil), masquees: n(a => a.masquee_par), a_traiter: n(aTraiter), critiques_a_traiter: n(a => aTraiter(a) && a.severite === 'critical'), silences_actifs: n(a => a.sommeil) });
  };
  const noter = (type, a, severite = 'info') => { const ts = jeu.maintenant(); (jeu.docs.evenements ??= { evenements: [] }).evenements.unshift({ id: `ev-${ts}-${Math.random()}`, ts, type, severite, source: 'daly-bms-server', message: `Alarme : ${a.description}, valeur ${a.valeur}`, alarme: { regle: a.regle, instance: a.instance } }); };
  const alarme = {
    /** Une alarme apparaît ; `retirer` la finit, vue ou non. */
    lever: a => { const x = { severite: 'warning', origine: 'promql', instance: '{}', etiquettes: '', etat: 'active_non_acquittee', active: true, acquittee: false, non_acquittes: 1, depuis_ms: jeu.maintenant(), valeur: 1, sommeil: null, masquee_par: null, ...a }; alarmes().push(x); noter('alarme_declenchee', x, 'avertissement'); compter(); },
    baisser: c => { const a = trouver(c); a.active = false; noter('alarme_resolue', a); if (a.acquittee) alarmes().splice(alarmes().indexOf(a), 1); compter(); },
  };
  commandes.push(
    [/^\/api\/v1\/alerts\/silences$/, () => ['silences', () => { jeu.docs.alertes.resume.silences_actifs += 1; }, 0]],
    [/^\/api\/v1\/alerts\/etat\/(acquitter|sommeil)$/, ([, geste], corps) => {
      if (corps.revenues) return ['revenues', () => { for (const x of alarmes().filter(y => !y.active)) alarmes().splice(alarmes().indexOf(x), 1); compter(); }, 0];
      const a = trouver(corps); if (!a) return null;
      return [`alarme:${corps.regle}:${corps.instance}`, () => {
        if (geste === 'acquitter') { a.acquittee = true; if (!a.active) alarmes().splice(alarmes().indexOf(a), 1); } else a.sommeil = { silence: ++silence, jusqu_ms: jeu.maintenant() + corps.duree_s * 1000, motif: corps.motif };
        compter();
      }, 0];
    }],
    [/^\/api\/v1\/alerts\/silences\/(\d+)\/expire$/, ([, n]) => { const a = alarmes().find(x => x.sommeil?.silence === Number(n)); return a && [`silence:${n}`, () => { a.sommeil = null; compter(); }, 0]; }],
  );
  return { journal, traces, evenements, alarme };
}
