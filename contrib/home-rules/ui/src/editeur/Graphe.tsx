// Le graphe GoRules d'un automatisme : palette (nœuds GoRules + nœuds « Maison »), panneau
// des objets, simulateur. La simulation passe par le moteur Rust du service
// (POST /api/simuler), jamais par le moteur WASM de l'éditeur (version différente).

import { AppstoreOutlined, CloseOutlined, PlayCircleOutlined, PlusOutlined } from '@ant-design/icons';
import {
  DecisionGraph,
  type DecisionGraphRef,
  type DecisionGraphType,
  GraphSimulator,
  type GraphSimulatorProps,
  NodeKind,
  NodeTypeKind,
  type Simulation,
  useDecisionGraphActions,
  useDecisionGraphRaw,
  useDecisionGraphState,
  useWasmReady,
} from '@gorules/jdm-editor';
import { VariableType } from '@gorules/zen-engine-wasm';
import { Editor } from '@monaco-editor/react';
import { App, Button, Input, Space, Tooltip, Typography } from 'antd';
import json5 from 'json5';
import React, { createContext, useCallback, useContext, useEffect, useMemo, useRef, useState } from 'react';

import { api } from '../api';
import { TagAction } from '../composants/JournalTable';
import { nomLieu, useCatalogue, CtxRoles } from '../contexte';
import { actionsPour, fusion, genre, json } from '../outils';
import { Icone } from '../composants/Icone';
import type { Contenu, Meta, Objet, ResultatSimulation } from '../types';
import { NOEUDS } from './noeuds';

export type DerniereSimulation = { r: ResultatSimulation; requete: Record<string, unknown> };

type CtxEd = {
  meta: Meta;
  majMeta: (m: Meta) => void;
  exemple: Record<string, unknown>;
  requeteDefaut: string;
  chargement: boolean;
  lancer: (graph: DecisionGraphType, context: unknown) => void;
  effacer: () => void;
};

const CtxEditeur = createContext<CtxEd | null>(null);
const useEd = () => useContext(CtxEditeur)!;

/** Nom de rôle : identifiant ZEN (lettres, chiffres, _), sans tiret. */
export const ROLE_VALIDE = /^[a-z_][a-z0-9_]*$/;
export function roleLibre(base: string, pris: Iterable<string>): string {
  const s = new Set(pris);
  const b = base.replace(/[^a-z0-9_]/g, '_') || 'objet';
  if (!s.has(b)) return b;
  for (let i = 2; ; i++) if (!s.has(`${b}_${i}`)) return `${b}_${i}`;
}

/** Contexte d'exemple (forme réelle de l'entrée) : sert au typage des expressions. */
export function exempleContexte(meta: Meta, parId: Record<string, Objet>): Record<string, unknown> {
  const n = new Date();
  const objets = Object.fromEntries(
    Object.entries(meta.objets ?? {}).map(([r, id]) => [r, parId[id]?.etat ?? { id, disponible: false }]),
  );
  return {
    declencheur: {
      type: 'evenement',
      objet: '',
      objet_id: '',
      bouton: 1,
      canal: 1,
      geste: 'appui',
      evenement: 'multi_press_complete',
      appuis: 1,
      crans: 1,
      cle: '',
      valeur: 0,
      avant: 0,
      id: '',
      cause: '',
    },
    maintenant: {
      iso: n.toISOString(),
      date: n.toISOString().slice(0, 10),
      heure: n.getHours(),
      minute: n.getMinutes(),
      jour: ((n.getDay() + 6) % 7) + 1,
      ts: Math.floor(n.getTime() / 1000),
    },
    soleil: { jour: true, lever: '08:30', coucher: '17:00' },
    objets,
    variables: {},
    maison: {},
    automatisme: { id: meta.id, nom: meta.nom, etat: meta.etat ?? 'observation' },
  };
}

/** Requête proposée au simulateur, tirée du premier déclencheur. */
function requeteDefaut(meta: Meta, parId: Record<string, Objet>): string {
  const d = meta.declencheurs?.[0];
  let decl: Record<string, unknown> = { type: 'simulation' };
  if (d?.type === 'evenement') {
    const molette = parId[meta.objets?.[d.objet] ?? '']?.molette;
    const geste = d.geste ?? (molette ? 'rotation_horaire' : 'appui');
    decl = {
      type: 'evenement',
      objet: d.objet,
      ...(d.canal ? { canal: d.canal } : {}),
      ...(d.bouton ? { bouton: d.bouton } : {}),
      geste,
      ...(geste.startsWith('rotation') ? { crans: 2 } : {}),
    };
  } else if (d?.type === 'etat') {
    decl = { type: 'etat', objet: d.objet, cle: d.cle ?? null, valeur: d.egal ?? (d.au_dessus !== undefined ? d.au_dessus + 1 : d.en_dessous !== undefined ? d.en_dessous - 1 : null), avant: null };
  } else if (d) {
    decl = { ...d };
  }
  return [
    '// Requête de simulation (JSON5). Les clés données ici complètent le contexte réel',
    '// (état actuel des objets) : par exemple objets: { lampe: { brightness_pct: 90 } }.',
    '// Rien n’est envoyé : les actions passent les garde-fous, sans exécution.',
    json5.stringify({ declencheur: decl }, null, 2),
    '',
  ].join('\n');
}

// ── Panneau de requête du simulateur (remplace celui de GoRules : il garde le typage
//    complet de l'entrée au lieu de le réduire à la requête) ─────────────────────────────

type PropsRequete = React.ComponentProps<NonNullable<GraphSimulatorProps['leftPanel']>>;

const PanneauRequete: React.FC<PropsRequete> = ({ defaultRequest, onChange, hasInputNode, loading, onRun }) => {
  const { message } = App.useApp();
  const [texte, setTexte] = useState(defaultRequest ?? '');
  const { stateStore, actions } = useDecisionGraphRaw();
  const wasm = useWasmReady();
  const { exemple } = useEd();

  useEffect(() => {
    if (!wasm) return;
    const n = stateStore.getState().decisionGraph.nodes.find((x) => x.type === NodeKind.Input);
    if (!n) return;
    let req: unknown = {};
    try {
      req = texte.trim() ? json5.parse(texte) : {};
    } catch {
      return;
    }
    actions.setNodeType(n.id, NodeTypeKind.InferredOutput, new VariableType(fusion(exemple, req)));
  }, [texte, wasm, exemple, stateStore, actions]);

  const lancer = () => {
    try {
      const parsed = texte.trim() ? json5.parse(texte) : null;
      onRun?.({ graph: stateStore.getState().decisionGraph, context: parsed });
    } catch (e) {
      message.error(`Requête illisible : ${(e as Error).message}`);
    }
  };

  return (
    <>
      <div className="grl-dg__simulator__section__bar grl-dg__simulator__section__bar--request">
        <Typography.Text style={{ fontSize: 13 }}>Requête</Typography.Text>
        <div className="grl-dg__simulator__section__bar__actions">
          <Tooltip title={!hasInputNode ? 'Il faut un nœud d’entrée' : 'Évaluer par le moteur du service (rien n’est envoyé)'}>
            <Button size="small" type="primary" icon={<PlayCircleOutlined />} loading={loading} disabled={!hasInputNode} onClick={lancer}>
              Simuler
            </Button>
          </Tooltip>
        </div>
      </div>
      <div className="grl-dg__simulator__section__content">
        <Editor
          language="javascript"
          value={texte}
          onChange={(t) => {
            setTexte(t ?? '');
            onChange?.(t ?? '');
          }}
          height="100%"
          theme={window.socleTheme?.sombre() ? 'vs-dark' : 'light'}
          onMount={(_, monaco) => {
            monaco.languages.typescript.javascriptDefaults.setDiagnosticsOptions({ noSyntaxValidation: true, noSemanticValidation: true });
          }}
          options={{ minimap: { enabled: false }, fontSize: 12, tabSize: 2, automaticLayout: true, lineNumbersMinChars: 3 }}
        />
      </div>
    </>
  );
};

const PanneauSimulateur: React.FC = () => {
  const { requeteDefaut, chargement, lancer, effacer } = useEd();
  return (
    <GraphSimulator
      defaultRequest={requeteDefaut}
      loading={chargement}
      onClear={effacer}
      onRun={({ graph, context }) => lancer(graph, context)}
      leftPanel={PanneauRequete}
    />
  );
};

// ── Panneau des objets : rôles de l'automatisme, catalogue ────────────────────────────

const PanneauObjets: React.FC = () => {
  const { meta, majMeta } = useEd();
  const { objets, parId, lieux } = useCatalogue();
  const { addNodes } = useDecisionGraphActions();
  const noeuds = useDecisionGraphState((s) => s.decisionGraph?.nodes ?? []);
  const [recherche, setRecherche] = useState('');
  const roles = meta.objets ?? {};

  const ajouterNoeud = (kind: string, nom: string, config: Record<string, unknown>) => {
    const x = Math.max(0, ...noeuds.map((n) => n.position?.x ?? 0)) + 60;
    const y = 40 + 90 * (noeuds.length % 6);
    addNodes([{ id: crypto.randomUUID(), type: 'customNode', name: nom, position: { x, y }, content: { kind, config } }]);
  };
  const ajouterRole = (o: Objet) => {
    const role = roleLibre(o.genre, Object.keys(roles));
    majMeta({ ...meta, objets: { ...roles, [role]: o.id } });
  };

  const liste = objets
    .filter((o) => `${o.nom} ${o.id} ${nomLieu(lieux, o.etat.lieu)}`.toLowerCase().includes(recherche.toLowerCase()))
    .sort((a, b) => a.genre.localeCompare(b.genre) || a.nom.localeCompare(b.nom, 'fr'));

  return (
    <div className="hr-panneau-objets">
      <Typography.Text strong>Rôles de l’automatisme</Typography.Text>
      <Typography.Paragraph type="secondary" className="hr-petit">
        Le graphe parle de rôles (<code>objets.lampe</code>), liés ici à des objets. Pour refaire le même automatisme
        ailleurs, on change la liaison, pas le graphe.
      </Typography.Paragraph>
      {Object.keys(roles).length === 0 && <Typography.Text type="secondary">Aucun rôle.</Typography.Text>}
      {Object.entries(roles).map(([r, id]) => {
        const o = parId[id];
        return (
          <div key={r} className="hr-panneau-objets__ligne">
            <div>
              <b>{r}</b> → {o ? `${genre(o.genre).icone} ${o.nom}` : id}
            </div>
            <Space size={4}>
              <Button size="small" onClick={() => ajouterNoeud('appareil.etat', `lire ${r}`, { objet: r })}>
                + lire
              </Button>
              {(!o || actionsPour(o).length > 0) && (
                <Tooltip title={o && !o.commandable ? 'Objet non commandable (page Matter : « Autoriser les commandes ») : la commande sera refusée' : undefined}>
                  <Button size="small" onClick={() => ajouterNoeud('appareil.commande', `commander ${r}`, { objet: r })}>
                    + commander
                  </Button>
                </Tooltip>
              )}
            </Space>
          </div>
        );
      })}
      <Typography.Text strong style={{ display: 'block', marginTop: 16 }}>
        Catalogue
      </Typography.Text>
      <Input.Search size="small" placeholder="Chercher un objet" allowClear onChange={(e) => setRecherche(e.target.value)} />
      <div className="hr-panneau-objets__catalogue">
        {liste.map((o) => (
          <div key={o.id} className="hr-panneau-objets__ligne">
            <div>
              {genre(o.genre).icone} {o.nom}{' '}
              <Typography.Text type="secondary" className="hr-petit">
                {o.id}
                {o.etat.lieu ? ` · ${nomLieu(lieux, o.etat.lieu)}` : ''}
              </Typography.Text>
            </div>
            <Tooltip title="Ajouter comme rôle de l’automatisme">
              <Button size="small" icon={<PlusOutlined />} onClick={() => ajouterRole(o)}>
                rôle
              </Button>
            </Tooltip>
          </div>
        ))}
      </div>
    </div>
  );
};

// ── Bandeau de résultat d'une simulation ──────────────────────────────────────────────

const Bandeau: React.FC<{ s: DerniereSimulation; fermer: () => void }> = ({ s, fermer }) => {
  const r = s.r;
  return (
    <div className="hr-bandeau">
      <Space wrap size={[6, 4]}>
        <Typography.Text strong>Simulation</Typography.Text>
        <Typography.Text type="secondary">{r.duree_us} µs</Typography.Text>
        {r.actions.length ? r.actions.map((a, i) => <TagAction key={i} a={a} />) : <Typography.Text type="secondary">aucune action</Typography.Text>}
        {r.minuteries.map((m) => (
          <Typography.Text key={m.id} className="hr-petit">
            <Icone nom="timer" /> {m.id} dans {m.dans_s} s
          </Typography.Text>
        ))}
        {r.annuler_minuteries.map((m) => (
          <Typography.Text key={m} className="hr-petit">
            <Icone nom="timer" /> annule {m}
          </Typography.Text>
        ))}
        {Object.keys(r.variables).length > 0 && <Typography.Text className="hr-petit">variables {JSON.stringify(r.variables)}</Typography.Text>}
        {Object.keys(r.maison).length > 0 && <Typography.Text className="hr-petit">maison {JSON.stringify(r.maison)}</Typography.Text>}
        {r.notifications.map((m, i) => (
          <Typography.Text key={i} className="hr-petit">
            <Icone nom="send" /> {m}
          </Typography.Text>
        ))}
        {r.note && <Typography.Text italic>« {r.note} »</Typography.Text>}
      </Space>
      <Button type="text" size="small" icon={<CloseOutlined />} onClick={fermer} />
    </div>
  );
};

// ── Le graphe ─────────────────────────────────────────────────────────────────────────

type Props = {
  doc: Contenu;
  setGraphe: (g: { nodes: Contenu['nodes']; edges: Contenu['edges'] }) => void;
  majMeta: (m: Meta) => void;
  onSimulation: (s: DerniereSimulation | null) => void;
};

// L'éditeur GoRules appelle `renderPanel({})` comme une fonction, pas comme un composant :
// elle doit rendre un élément, sans quoi les hooks du panneau s'exécuteraient dans le
// composant de GoRules (erreur React n° 310 à l'ouverture).
const PANNEAUX = [
  { id: 'objets', title: 'Objets', icon: <AppstoreOutlined />, renderPanel: () => <PanneauObjets /> },
  { id: 'simulateur', title: 'Simulateur', icon: <PlayCircleOutlined />, renderPanel: () => <PanneauSimulateur />, hideHeader: true },
];

export const Graphe: React.FC<Props> = ({ doc, setGraphe, majMeta, onSimulation }) => {
  const { message } = App.useApp();
  const { parId } = useCatalogue();
  const ref = useRef<DecisionGraphRef>(null);
  const docRef = useRef(doc);
  docRef.current = doc;
  const [simulation, setSimulation] = useState<Simulation | undefined>();
  const [derniere, setDerniere] = useState<DerniereSimulation | null>(null);
  const [chargement, setChargement] = useState(false);
  const wasm = useWasmReady();

  const valeur = useMemo(() => ({ nodes: doc.nodes, edges: doc.edges }), [doc.nodes, doc.edges]);
  const exemple = useMemo(() => exempleContexte(doc.santuario, parId), [doc.santuario, parId]);
  // Requête proposée : figée à l'ouverture (la saisie de l'utilisateur ne doit pas être écrasée).
  const [requete] = useState(() => requeteDefaut(doc.santuario, parId));

  // Typage de l'entrée pour la complétion des expressions, sans attendre une simulation.
  const entreeId = doc.nodes.find((n) => n.type === 'inputNode')?.id;
  useEffect(() => {
    if (!wasm || !entreeId) return;
    const t = setTimeout(() => ref.current?.setNodeType(entreeId, NodeTypeKind.InferredOutput, new VariableType(exemple)), 50);
    return () => clearTimeout(t);
  }, [wasm, entreeId, exemple]);

  const lancer = useCallback(
    async (graph: DecisionGraphType, context: unknown) => {
      const contenu = json({ ...docRef.current, nodes: graph.nodes, edges: graph.edges }) as Contenu;
      const req = (context && typeof context === 'object' ? context : {}) as Record<string, unknown>;
      const { declencheur, ...autres } = req;
      setChargement(true);
      try {
        let r = await api.simuler(contenu, declencheur);
        if (Object.keys(autres).length) r = await api.simuler(contenu, declencheur, fusion(r.entree, autres));
        setSimulation({ result: { performance: `${r.duree_us} µs`, result: r.sortie, snapshot: graph, trace: (r.trace ?? {}) as any } });
        const d = { r, requete: req };
        setDerniere(d);
        onSimulation(d);
      } catch (e) {
        setSimulation({ error: { title: 'Erreur', message: (e as Error).message, data: {} } });
        setDerniere(null);
        onSimulation(null);
      } finally {
        setChargement(false);
      }
    },
    [onSimulation],
  );

  const effacer = useCallback(() => {
    setSimulation(undefined);
    setDerniere(null);
  }, []);

  const ctx = useMemo<CtxEd>(
    () => ({ meta: doc.santuario, majMeta, exemple, requeteDefaut: requete, chargement, lancer, effacer }),
    [doc.santuario, majMeta, exemple, requete, chargement, lancer, effacer],
  );

  const changement = useCallback(
    (g: DecisionGraphType) => {
      // Nœuds refusés par le service : JavaScript (accès réseau) et sous-graphes.
      const refuses = g.nodes.filter((n) => n.type === 'functionNode' || n.type === 'decisionNode');
      if (refuses.length) {
        message.warning('Les nœuds Function (JavaScript) et les sous-graphes sont refusés par le service.');
        ref.current?.removeNodes(refuses.map((n) => n.id));
        return;
      }
      setGraphe(json({ nodes: g.nodes, edges: g.edges }) as any);
    },
    [setGraphe, message],
  );

  return (
    <CtxEditeur.Provider value={ctx}>
      <CtxRoles.Provider value={doc.santuario.objets ?? {}}>
        <div className="hr-graphe">
          {derniere && <Bandeau s={derniere} fermer={effacer} />}
          <div className="hr-graphe__zone">
            <DecisionGraph
              ref={ref}
              value={valeur as any}
              onChange={changement}
              customNodes={NOEUDS}
              panels={PANNEAUX}
              simulate={simulation}
              name={`${doc.santuario.id}.json`}
            />
          </div>
        </div>
      </CtxRoles.Provider>
    </CtxEditeur.Provider>
  );
};
