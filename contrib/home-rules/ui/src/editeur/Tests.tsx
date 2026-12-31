import { CheckCircleTwoTone, CloseCircleTwoTone, CopyOutlined, DeleteOutlined, ExperimentOutlined, PlusOutlined } from '@ant-design/icons';
import { Editor } from '@monaco-editor/react';
import { Alert, Button, Col, Collapse, Empty, Input, Popconfirm, Row, Space, Tooltip, Typography } from 'antd';
import React, { useEffect, useState } from 'react';

import { canon } from '../outils';
import { jeton } from '../theme';
import type { CasTest, Contenu, ResultatTest } from '../types';
import type { DerniereSimulation } from './Graphe';

/** Éditeur JSON : ne remonte que du JSON valide. */
export const EditeurJson: React.FC<{ valeur: unknown; onChange: (v: any) => void; hauteur?: number; lectureSeule?: boolean }> = ({
  valeur,
  onChange,
  hauteur = 200,
  lectureSeule,
}) => {
  const [texte, setTexte] = useState(() => JSON.stringify(valeur, null, 2));
  const [erreur, setErreur] = useState<string | null>(null);
  useEffect(() => {
    // Mise à jour venue d'ailleurs : on remplace le texte s'il ne représente plus la valeur.
    try {
      if (canon(JSON.parse(texte)) === canon(valeur)) return;
    } catch {
      /* texte en cours de saisie */
    }
    setTexte(JSON.stringify(valeur, null, 2));
    setErreur(null);
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [canon(valeur)]);
  return (
    <div>
      <div className="hr-editeur-json" style={{ height: hauteur }}>
        <Editor
          language="json"
          value={texte}
          theme={window.socleTheme?.sombre() ? 'vs-dark' : 'light'}
          onChange={(t) => {
            setTexte(t ?? '');
            try {
              const v = JSON.parse(t ?? '');
              setErreur(null);
              onChange(v);
            } catch (e) {
              setErreur((e as Error).message);
            }
          }}
          options={{
            readOnly: lectureSeule,
            minimap: { enabled: false },
            fontSize: 12,
            tabSize: 2,
            automaticLayout: true,
            lineNumbersMinChars: 3,
            scrollBeyondLastLine: false,
          }}
        />
      </div>
      {erreur && (
        <Typography.Text type="danger" className="hr-petit">
          JSON invalide (non pris en compte) : {erreur}
        </Typography.Text>
      )}
    </div>
  );
};

/** Action réduite à ce que compare le service (automatisme.rs, `reduite`). */
function reduite(a: Record<string, unknown>) {
  const r: Record<string, unknown> = {};
  for (const k of ['objet', 'zone', 'genre', 'action', 'valeur']) if (a[k] !== undefined && a[k] !== null) r[k] = a[k];
  return r;
}

/** Cas de test tiré d'une simulation : déclencheur, état des rôles réduit aux clés lues par
 *  le graphe, actions produites (avant garde-fous, comme les compare le service). */
export function testDepuisSimulation(s: DerniereSimulation, doc: Contenu): CasTest {
  const texte = JSON.stringify(doc.nodes);
  const lues = new Map<string, Set<string>>();
  for (const m of texte.matchAll(/objets\.([a-z_][a-z0-9_]*)\.([A-Za-z_][A-Za-z0-9_]*)/g)) {
    if (!lues.has(m[1])) lues.set(m[1], new Set());
    lues.get(m[1])!.add(m[2]);
  }
  const objets: Record<string, Record<string, unknown>> = {};
  for (const [role, etat] of Object.entries((s.r.entree.objets ?? {}) as Record<string, Record<string, unknown>>)) {
    const garder = new Set(['disponible', 'on', ...(lues.get(role) ?? [])]);
    objets[role] = Object.fromEntries(Object.entries(etat).filter(([k]) => garder.has(k)));
  }
  const decl = { ...((s.r.entree.declencheur ?? {}) as Record<string, unknown>) };
  delete decl.objet_id;
  const produites = [
    ...(((s.r.sortie?.actions as unknown[]) ?? []).filter((a) => a && typeof a === 'object') as Record<string, unknown>[]),
    ...s.r.effets.filter((e) => e.type === 'action'),
  ].map(reduite);
  const g = String(decl.geste ?? decl.type ?? 'simulation');
  const nonVide = (o: unknown): o is Record<string, unknown> =>
    !!o && typeof o === 'object' && Object.keys(o as object).length > 0;
  const entree: Record<string, unknown> = { declencheur: decl, objets };
  if (nonVide(s.r.entree.variables)) entree.variables = s.r.entree.variables;
  if (nonVide(s.r.entree.maison)) entree.maison = s.r.entree.maison;
  // Effets des nœuds Notification et Variable : comparés aussi par le service.
  const attendu: Record<string, unknown> = { actions: produites };
  if (s.r.notifications.length) attendu.notifications = s.r.notifications;
  if (nonVide(s.r.variables)) attendu.variables = s.r.variables;
  return {
    nom: `${g}${decl.crans ? ` ${decl.crans} cran(s)` : ''} (simulation du ${new Date().toLocaleString('fr-FR')})`,
    entree,
    attendu,
  };
}

type Props = {
  doc: Contenu;
  maj: (t: CasTest[]) => void;
  resultats: ResultatTest[] | null;
  lancer: () => void;
  enCours: boolean;
  derniereSim: DerniereSimulation | null;
};

export const Tests: React.FC<Props> = ({ doc, maj, resultats, lancer, enCours, derniereSim }) => {
  const tests = doc.santuario.tests ?? [];
  const [ouverts, setOuverts] = useState<string[]>([]);
  const parNom = new Map((resultats ?? []).map((r) => [r.nom, r]));
  const reussis = (resultats ?? []).filter((r) => r.ok).length;
  const majTest = (i: number, t: CasTest) => maj(tests.map((x, j) => (j === i ? t : x)));
  const noms = tests.map((t) => t.nom);
  const doublons = noms.filter((n, i) => noms.indexOf(n) !== i);

  const ajouter = (t: CasTest) => {
    maj([...tests, t]);
    setOuverts([...ouverts, String(tests.length)]);
  };

  return (
    <div className="hr-onglet">
      <Space wrap className="hr-barre">
        <Button type="primary" icon={<ExperimentOutlined />} loading={enCours} onClick={lancer}>
          Exécuter les tests
        </Button>
        <Button
          icon={<PlusOutlined />}
          onClick={() =>
            ajouter({
              nom: `test ${tests.length + 1}`,
              entree: { declencheur: { geste: 'appui' }, objets: {} },
              attendu: { actions: [] },
            })
          }
        >
          Ajouter un test
        </Button>
        <Tooltip title={derniereSim ? 'Entrée et actions de la dernière simulation (onglet Graphe)' : 'Lancer d’abord une simulation dans l’onglet Graphe'}>
          <Button disabled={!derniereSim} onClick={() => derniereSim && ajouter(testDepuisSimulation(derniereSim, doc))}>
            Ajouter la dernière simulation
          </Button>
        </Tooltip>
        {resultats && (
          <Typography.Text type={reussis === resultats.length ? 'success' : 'danger'}>
            {reussis}/{resultats.length} réussi(s)
          </Typography.Text>
        )}
      </Space>
      <Typography.Paragraph type="secondary" className="hr-petit">
        Chaque test part d’un contexte vide complété par son <b>entrée</b> (<code>declencheur</code>,{' '}
        <code>objets</code>, <code>variables</code>, <code>maison</code>, <code>maintenant</code>…). Dans{' '}
        <b>l’attendu</b>, <code>actions</code> est comparé en entier (ordre libre, avant garde-fous) ; les autres clés
        données (<code>note</code>…) sont comparées à la sortie du graphe. Les tests tournent à chaque
        enregistrement, sur la version de l’éditeur ici ; un automatisme dont un test échoue ne peut pas être actif.
      </Typography.Paragraph>
      {doublons.length > 0 && <Alert type="warning" showIcon message={`Noms de tests en double : ${[...new Set(doublons)].join(', ')}`} className="hr-barre" />}
      {tests.length === 0 ? (
        <Empty description="Aucun test" />
      ) : (
        <Collapse
          activeKey={ouverts}
          onChange={(k) => setOuverts(k as string[])}
          items={tests.map((t, i) => {
            const r = parNom.get(t.nom);
            return {
              key: String(i),
              label: (
                <Space>
                  {r ? (
                    r.ok ? (
                      <CheckCircleTwoTone twoToneColor={jeton('--s-bon')} />
                    ) : (
                      <CloseCircleTwoTone twoToneColor={jeton('--s-alarme-critique')} />
                    )
                  ) : (
                    <span className="hr-pastille" />
                  )}
                  <span>{t.nom}</span>
                  {r && !r.ok && (
                    <Typography.Text type="danger" className="hr-petit">
                      {r.erreur}
                    </Typography.Text>
                  )}
                </Space>
              ),
              extra: (
                <Space size={0} onClick={(e) => e.stopPropagation()}>
                  <Tooltip title="Dupliquer">
                    <Button
                      size="small"
                      type="text"
                      icon={<CopyOutlined />}
                      onClick={() => ajouter({ ...JSON.parse(JSON.stringify(t)), nom: `${t.nom} (copie)` })}
                    />
                  </Tooltip>
                  <Popconfirm title="Supprimer ce test ?" onConfirm={() => maj(tests.filter((_, j) => j !== i))} okText="Supprimer" cancelText="Annuler">
                    <Button size="small" type="text" danger icon={<DeleteOutlined />} />
                  </Popconfirm>
                </Space>
              ),
              children: (
                <div>
                  <Input
                    addonBefore="Nom"
                    value={t.nom}
                    onChange={(e) => majTest(i, { ...t, nom: e.target.value })}
                    style={{ maxWidth: 620, marginBottom: 8 }}
                  />
                  <Row gutter={12}>
                    <Col xs={24} lg={12}>
                      <Typography.Text strong>Entrée</Typography.Text>
                      <EditeurJson valeur={t.entree} onChange={(v) => majTest(i, { ...t, entree: v })} hauteur={240} />
                    </Col>
                    <Col xs={24} lg={12}>
                      <Typography.Text strong>Attendu</Typography.Text>
                      <EditeurJson valeur={t.attendu} onChange={(v) => majTest(i, { ...t, attendu: v })} hauteur={240} />
                    </Col>
                  </Row>
                </div>
              ),
            };
          })}
        />
      )}
    </div>
  );
};
