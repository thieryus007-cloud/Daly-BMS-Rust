// Onglet « Programme » d'un programme Logic-Mesh : blocs, liens et valeurs en direct du
// moteur (GET /api/automatismes/:id/direct). L'édition se fait dans l'éditeur graphique
// (/programmes, F14) ou dans l'onglet JSON.

import { NodeIndexOutlined } from '@ant-design/icons';
import { Alert, Button, Space, Table, Tooltip, Typography } from 'antd';
import React, { useEffect, useState } from 'react';

import { api } from '../api';
import type { BlocLm, Contenu, ProgrammeLm } from '../types';

const texte = (v: unknown) => (v === undefined || v === null ? '—' : typeof v === 'object' ? JSON.stringify(v) : String(v));

type Ligne = { u: string; b: BlocLm };

export const Programme: React.FC<{ id: string; doc: Contenu; charge: boolean; modifie: boolean }> = ({ id, doc, charge, modifie }) => {
  const [direct, setDirect] = useState<ProgrammeLm | null>(null);
  const [erreur, setErreur] = useState<string | null>(null);

  useEffect(() => {
    setDirect(null);
    setErreur(null);
    if (!charge) return;
    let fini = false;
    const lire = async () => {
      try {
        const p = await api.direct(id);
        if (!fini) {
          setDirect(p);
          setErreur(null);
        }
      } catch (e) {
        if (!fini) setErreur((e as Error).message);
      }
    };
    lire();
    const t = setInterval(lire, 2000);
    return () => {
      fini = true;
      clearInterval(t);
    };
  }, [id, charge]);

  const p = doc.programme;
  if (!p) return null;
  const nomBloc = (u: string) => {
    const b = p.blocks[u];
    return b ? b.label || b.name : u.slice(0, 8);
  };
  const source: Record<string, string> = {};
  for (const l of Object.values(p.links ?? {})) {
    source[`${l.targetBlockUuid}/${l.targetBlockPinName}`] = `${nomBloc(l.sourceBlockUuid)}.${l.sourceBlockPinName}`;
  }
  const lignes: Ligne[] = Object.entries(p.blocks ?? {}).map(([u, b]) => ({ u, b }));

  const entrees = ({ u, b }: Ligne) => {
    const vivant = direct?.blocks[u]?.inputs ?? {};
    const noms = [...new Set([...Object.keys(b.inputs ?? {}), ...Object.keys(vivant)])].filter(
      (n) => source[`${u}/${n}`] || (b.inputs?.[n]?.value ?? null) !== null || (vivant[n]?.value ?? null) !== null,
    );
    if (!noms.length) return <Typography.Text type="secondary">aucune</Typography.Text>;
    return (
      <ul className="hr-liste">
        {noms.map((n) => {
          const lien = source[`${u}/${n}`];
          return (
            <li key={n}>
              <b>{n}</b> {lien ? `← ${lien}` : `= ${texte(b.inputs?.[n]?.value)}`}
              {direct && (lien || texte(vivant[n]?.value) !== texte(b.inputs?.[n]?.value)) && (
                <Typography.Text type="secondary"> ({texte(vivant[n]?.value)})</Typography.Text>
              )}
            </li>
          );
        })}
      </ul>
    );
  };

  const sorties = ({ u }: Ligne) => {
    const o = direct?.blocks[u]?.outputs;
    if (!o) return <Typography.Text type="secondary">—</Typography.Text>;
    return (
      <ul className="hr-liste">
        {Object.entries(o).map(([n, v]) => (
          <li key={n}>
            <b>{n}</b> = {texte(v.value)}
          </li>
        ))}
      </ul>
    );
  };

  return (
    <Space direction="vertical" style={{ width: '100%' }}>
      <Alert
        type="info"
        showIcon
        message="Programme Logic-Mesh : il tourne en continu, sans déclencheurs. Les blocs Action passent par les garde-fous et l'état de l'automatisme (en observation, rien n'est envoyé : décisions au journal)."
      />
      <Tooltip title={modifie ? 'Enregistrez ou annulez d’abord les modifications faites ici' : 'Blocs et liens à dessiner ; une nouvelle version à l’enregistrement'}>
        <Button
          type="primary"
          icon={<NodeIndexOutlined />}
          disabled={modifie}
          href={`/programmes?id=${encodeURIComponent(id)}`}
        >
          Ouvrir l'éditeur graphique
        </Button>
      </Tooltip>
      {!charge && <Alert type="warning" showIcon message="Programme non chargé : automatisme inactif, suspendu ou en erreur de chargement." />}
      {modifie && <Alert type="warning" showIcon message="Modifications non enregistrées : les valeurs en direct sont celles de la version enregistrée." />}
      {erreur && <Alert type="error" showIcon message={`Valeurs en direct indisponibles : ${erreur}`} />}
      <Table<Ligne>
        rowKey="u"
        size="small"
        pagination={false}
        dataSource={lignes}
        columns={[
          {
            title: 'Bloc',
            render: (_, { u, b }) => (
              <Space direction="vertical" size={0}>
                <b>{b.label || b.name}</b>
                <Typography.Text type="secondary" className="hr-petit">
                  {b.lib}/{b.name} · {u.slice(0, 8)}
                </Typography.Text>
              </Space>
            ),
          },
          { title: 'Entrées (valeur en direct)', render: (_, l) => entrees(l) },
          { title: 'Sorties en direct', render: (_, l) => sorties(l) },
        ]}
      />
    </Space>
  );
};
