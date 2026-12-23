import { ArrowLeftOutlined, ExperimentOutlined, SaveOutlined, UndoOutlined } from '@ant-design/icons';
import { Alert, App, Badge, Button, Popconfirm, Result, Segmented, Space, Spin, Tabs, Tag, Tooltip, Typography } from 'antd';
import React, { useCallback, useEffect, useMemo, useState } from 'react';

import { aller, garde } from '../App';
import { api, ErreurApi } from '../api';
import { JournalTable } from '../composants/JournalTable';
import { Graphe, type DerniereSimulation } from '../editeur/Graphe';
import { JsonBrut } from '../editeur/JsonBrut';
import { Parametres } from '../editeur/Parametres';
import { Programme } from '../editeur/Programme';
import { Tests } from '../editeur/Tests';
import { Versions } from '../editeur/Versions';
import { date, depuis, egaux, json } from '../outils';
import type { CasTest, Contenu, EtatAut, FicheAut, Meta, ResultatTest } from '../types';
import { listeEchecs, useChangerEtat } from './Automatismes';

const echapper = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');

/** Renomme un rôle partout : liaisons, déclencheurs, nœuds « Maison », expressions, tests. */
function renommer(doc: Contenu, ancien: string, nouveau: string): Contenu {
  const d = json(doc);
  const m = d.santuario;
  m.objets = Object.fromEntries(Object.entries(m.objets ?? {}).map(([r, id]) => [r === ancien ? nouveau : r, id]));
  m.declencheurs = (m.declencheurs ?? []).map((x) => ('objet' in x && x.objet === ancien ? { ...x, objet: nouveau } : x));
  const re = new RegExp(`\\bobjets\\.${echapper(ancien)}\\b`, 'g');
  const texte = (v: unknown): unknown =>
    typeof v === 'string'
      ? v.replace(re, `objets.${nouveau}`)
      : Array.isArray(v)
        ? v.map(texte)
        : v && typeof v === 'object'
          ? Object.fromEntries(Object.entries(v).map(([k, x]) => [k, texte(x)]))
          : v;
  if (d.programme) {
    for (const b of Object.values(d.programme.blocks ?? {})) {
      const o = b.inputs?.objet;
      if (b.lib === 'santuario' && o?.value === ancien) o.value = nouveau;
    }
  } else {
    d.nodes = d.nodes.map((n) => {
      const c = texte(n.content) as any;
      if (n.type === 'customNode' && c?.config?.objet === ancien) c.config.objet = nouveau;
      return { ...n, content: c };
    });
  }
  m.tests = (m.tests ?? []).map((t) => {
    const e = json(t);
    const o = (e.entree as any)?.objets;
    if (o && ancien in o) {
      o[nouveau] = o[ancien];
      delete o[ancien];
    }
    const a = (e.attendu as any)?.actions;
    if (Array.isArray(a)) for (const x of a) if (x?.objet === ancien) x.objet = nouveau;
    return e;
  });
  return d;
}

function usages(doc: Contenu, role: string): number {
  const re = new RegExp(`\\bobjets\\.${echapper(role)}\\b`, 'g');
  const decl = (doc.santuario.declencheurs ?? []).filter((x) => 'objet' in x && x.objet === role).length;
  if (doc.programme) {
    return decl + Object.values(doc.programme.blocks ?? {}).filter((b) => b.lib === 'santuario' && b.inputs?.objet?.value === role).length;
  }
  const noeuds = doc.nodes.filter((n) => n.type === 'customNode' && n.content?.config?.objet === role).length;
  const expr = (JSON.stringify(doc.nodes).match(re) ?? []).length;
  return decl + noeuds + expr;
}

export const Editeur: React.FC<{ id: string }> = ({ id }) => {
  const { message, modal } = App.useApp();
  const [original, setOriginal] = useState<Contenu | null>(null);
  const [doc, setDoc] = useState<Contenu | null>(null);
  const [introuvable, setIntrouvable] = useState<string | null>(null);
  const [fiche, setFiche] = useState<FicheAut | null>(null);
  const [onglet, setOnglet] = useState('graphe');
  const [resultats, setResultats] = useState<ResultatTest[] | null>(null);
  const [derniereSim, setDerniereSim] = useState<DerniereSimulation | null>(null);
  const [enCours, setEnCours] = useState<'' | 'enregistrer' | 'tester'>('');

  const modifie = !!doc && !!original && !egaux(doc, original);
  useEffect(() => {
    garde.modifie = modifie;
  }, [modifie]);
  useEffect(
    () => () => {
      garde.modifie = false;
    },
    [],
  );

  const charger = useCallback(async () => {
    try {
      const c = await api.lire(id);
      setOriginal(c);
      setDoc(c);
      setIntrouvable(null);
    } catch (e) {
      setIntrouvable((e as Error).message);
    }
  }, [id]);

  const lireFiche = useCallback(async () => {
    try {
      const l = await api.automatismes();
      setFiche(l.automatismes.find((a) => a.id === id) ?? null);
    } catch {
      /* l'en-tête affiche déjà l'état du service */
    }
  }, [id]);

  useEffect(() => {
    charger();
    lireFiche();
    const t = setInterval(lireFiche, 10_000);
    return () => clearInterval(t);
  }, [charger, lireFiche]);

  const changerEtat = useChangerEtat(
    useCallback(() => {
      lireFiche();
      charger();
    }, [lireFiche, charger]),
  );

  const setGraphe = useCallback((g: { nodes: Contenu['nodes']; edges: Contenu['edges'] }) => {
    setDoc((d) => (d ? { ...d, nodes: g.nodes, edges: g.edges } : d));
  }, []);
  const majMeta = useCallback((m: Meta) => setDoc((d) => (d ? { ...d, santuario: m } : d)), []);
  const majTests = useCallback(
    (t: CasTest[]) => setDoc((d) => (d ? { ...d, santuario: { ...d.santuario, tests: t } } : d)),
    [],
  );

  const tester = async () => {
    if (!doc) return;
    setEnCours('tester');
    try {
      const r = await api.tester(json(doc));
      setResultats(r.tests);
      if (r.echecs) message.warning(`${r.echecs} test(s) en échec sur ${r.tests.length}`);
      else message.success(`${r.tests.length} test(s) réussi(s)`);
    } catch (e) {
      modal.error({ title: `Tests impossibles : ${(e as Error).message}`, width: 640 });
    } finally {
      setEnCours('');
    }
  };

  /** Règle prioritaire : l'enregistrement est confirmé (la nouvelle version s'applique aussitôt). */
  const enregistrer = () => {
    if (!doc) return;
    if (doc.santuario.prioritaire || original?.santuario.prioritaire) {
      modal.confirm({
        title: `Enregistrer la règle prioritaire « ${doc.santuario.nom} » ?`,
        content:
          'La nouvelle version remplace aussitôt celle en service (règle d’énergie). Ses tests sont relancés à l’enregistrement.',
        okText: 'Enregistrer',
        cancelText: 'Annuler',
        onOk: ecrire,
      });
    } else {
      ecrire();
    }
  };

  const ecrire = async () => {
    if (!doc) return;
    setEnCours('enregistrer');
    try {
      const r = await api.ecrire(id, json(doc));
      setResultats(r.tests);
      const c = await api.lire(id);
      setOriginal(c);
      setDoc(c);
      const ech = r.tests.filter((t) => !t.ok).length;
      if (r.erreur_chargement) modal.error({ title: 'Enregistré, mais le programme ne tourne pas', content: r.erreur_chargement, width: 640 });
      else if (r.version === null) message.info('Aucun changement : le fichier est identique');
      else if (ech) message.warning(`Enregistré (version ${r.version}), ${ech} test(s) en échec`);
      else message.success(`Enregistré (version ${r.version}), ${r.tests.length} test(s) réussi(s)`);
      lireFiche();
    } catch (e) {
      const err = e as ErreurApi;
      if (err.details?.tests) setResultats(err.details.tests);
      modal.error({ title: `Non enregistré : ${err.message}`, content: listeEchecs(err.details?.tests), width: 640 });
    } finally {
      setEnCours('');
    }
  };

  const echecs = (resultats ?? []).filter((r) => !r.ok).length;
  const estProgramme = !!doc?.programme;
  const items = useMemo(() => {
    if (!doc || !original) return [];
    const parametres = {
      key: 'parametres',
      label: estProgramme ? 'Rôles' : 'Rôles et déclencheurs',
      children: (
        <Parametres
          meta={doc.santuario}
          maj={majMeta}
          renommerRole={(a, n) => setDoc((d) => (d ? renommer(d, a, n) : d))}
          usages={(r) => usages(doc, r)}
        />
      ),
    };
    const fin = [
      {
        key: 'versions',
        label: 'Versions',
        children: <Versions id={id} actuel={original} brouillon={doc} modifie={modifie} apresRestauration={charger} />,
      },
      { key: 'journal', label: 'Journal', children: <JournalTable automatisme={id} /> },
      { key: 'json', label: 'JSON', children: <JsonBrut id={id} doc={doc} appliquer={setDoc} /> },
    ];
    if (estProgramme) {
      return [
        { key: 'programme', label: 'Programme', children: <Programme id={id} doc={doc} charge={!!fiche?.charge} modifie={modifie} /> },
        parametres,
        ...fin,
      ];
    }
    return [
      {
        key: 'graphe',
        label: 'Graphe',
        children: <Graphe doc={doc} setGraphe={setGraphe} majMeta={majMeta} onSimulation={setDerniereSim} />,
      },
      parametres,
      {
        key: 'tests',
        label: (
          <Badge count={echecs} size="small" offset={[8, 0]}>
            Tests ({doc.santuario.tests?.length ?? 0})
          </Badge>
        ),
        children: (
          <Tests doc={doc} maj={majTests} resultats={resultats} lancer={tester} enCours={enCours === 'tester'} derniereSim={derniereSim} />
        ),
      },
      ...fin,
    ];
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [doc, original, resultats, derniereSim, enCours, modifie, echecs, id, estProgramme, fiche?.charge]);

  if (introuvable) {
    return (
      <Result
        status="404"
        title={`Automatisme « ${id} »`}
        subTitle={introuvable}
        extra={<Button onClick={() => aller('#/automatismes')}>Retour à la liste</Button>}
      />
    );
  }
  if (!doc || !original) return <Spin className="hr-attente" />;

  const etat: EtatAut = (fiche?.etat ?? original.santuario.etat ?? 'observation') as EtatAut;

  return (
    <div className="hr-editeur">
      <div className="hr-editeur__entete">
        <Button
          type="text"
          icon={<ArrowLeftOutlined />}
          onClick={() => aller(`#/automatismes?onglet=${estProgramme ? 'programmes' : 'graphes'}`)}
        />
        <Space direction="vertical" size={0} className="hr-editeur__titre">
          <Typography.Text strong className="hr-editeur__nom">
            {doc.santuario.nom || '(sans nom)'}
          </Typography.Text>
          <Typography.Text type="secondary" className="hr-petit">
            {id}.json
            {fiche ? ` · dernier déclenchement ${depuis(fiche.dernier_ms)}` : ''}
            {fiche?.dernier_ms ? ` (${date(fiche.dernier_ms)})` : ''}
          </Typography.Text>
        </Space>
        <Tooltip title={modifie ? 'Enregistrez d’abord les modifications' : 'Bascule enregistrée aussitôt'}>
          <Segmented<EtatAut>
            value={etat}
            disabled={modifie}
            onChange={(v) => changerEtat({ id, nom: doc.santuario.nom, prioritaire: original?.santuario.prioritaire }, v)}
            options={['inactif', 'observation', 'actif']}
          />
        </Tooltip>
        {fiche?.suspendu && <Tag color="red">suspendu : {fiche.suspendu}</Tag>}
        {fiche?.derniere_erreur && (
          <Tooltip title={fiche.derniere_erreur}>
            <Tag color="red">erreur à la dernière exécution</Tag>
          </Tooltip>
        )}
        <div className="hr-espace" />
        {modifie && <Tag color="orange">modifié</Tag>}
        {!estProgramme && (
          <Button icon={<ExperimentOutlined />} loading={enCours === 'tester'} onClick={tester}>
            Tester
          </Button>
        )}
        <Popconfirm
          title="Annuler toutes les modifications ?"
          onConfirm={() => setDoc(original)}
          disabled={!modifie}
          okText="Annuler les modifications"
          cancelText="Garder"
        >
          <Button icon={<UndoOutlined />} disabled={!modifie}>
            Annuler
          </Button>
        </Popconfirm>
        <Button type="primary" icon={<SaveOutlined />} disabled={!modifie} loading={enCours === 'enregistrer'} onClick={enregistrer}>
          Enregistrer
        </Button>
      </div>
      {etat === 'actif' && (
        <Alert
          type="warning"
          showIcon
          banner
          message="Automatisme actif : ses commandes sont réellement envoyées. Une modification enregistrée prend effet aussitôt."
        />
      )}
      <Tabs
        className="hr-onglets"
        activeKey={estProgramme && onglet === 'graphe' ? 'programme' : onglet}
        onChange={setOnglet}
        items={items}
      />
    </div>
  );
};
