import { ReloadOutlined } from '@ant-design/icons';
import { App, Button, Descriptions, Empty, Select, Space, Switch, Table, Tag, Tooltip, Typography } from 'antd';
import React, { useCallback, useEffect, useState } from 'react';

import { aller } from '../App';
import { api } from '../api';
import { useCatalogue } from '../contexte';
import { COULEUR_DECISION, date, texteValeur } from '../outils';
import type { ActionJugee, Execution } from '../types';

export const BlocJson: React.FC<{ valeur: unknown; hauteur?: number }> = ({ valeur, hauteur }) => (
  <pre className="hr-json" style={hauteur ? { maxHeight: hauteur } : undefined}>
    {JSON.stringify(valeur, null, 2)}
  </pre>
);

export function resumeDeclenchement(d: Record<string, any> | null): string {
  if (!d) return '—';
  const t = d.type ?? '?';
  switch (t) {
    case 'evenement':
      return [
        d.objet,
        d.canal ? `canal ${d.canal}` : d.bouton ? `bouton ${d.bouton}` : '',
        d.geste,
        d.crans ? `${d.crans} cran(s)` : '',
        d.cause ? `(cause : ${d.cause})` : '',
      ]
        .filter(Boolean)
        .join(' · ');
    case 'etat':
      return `${d.objet}${d.cle ? `.${d.cle}` : ''} : ${texteValeur(d.avant)} → ${texteValeur(d.valeur)}${d.cause ? ` (cause : ${d.cause})` : ''}`;
    case 'minuterie':
      return `minuterie « ${d.id} »`;
    case 'heure':
      return `heure ${d.a}`;
    case 'soleil':
      return `soleil : ${d.evenement}${d.decalage_min ? ` ${d.decalage_min} min` : ''}`;
    case 'intervalle':
      return `intervalle ${d.secondes} s`;
    case 'programme':
      return `programme : bloc ${String(d.bloc ?? '?').slice(0, 8)}${d.front ? ` (front ${d.front})` : ''}`;
    case 'table':
      return `table « ${d.table} » v${d.version}`;
    default:
      return t;
  }
}

export const TagAction: React.FC<{ a: ActionJugee }> = ({ a }) => {
  const { parId } = useCatalogue();
  if (a.notification !== undefined) {
    return (
      <Tooltip title={a.notification}>
        <Tag color={COULEUR_DECISION[a.decision] ?? 'default'}>✉ notification · {a.decision}</Tag>
      </Tooltip>
    );
  }
  const cible = a.objet ? (parId[a.objet]?.nom ?? a.objet) : a.zone ? `zone ${a.zone}` : '?';
  const v = a.valeur === null || a.valeur === undefined ? '' : ` ${texteValeur(a.valeur)}`;
  return (
    <Tooltip title={a.raison ? texteValeur(a.raison) : a.role ? `rôle « ${a.role} »` : undefined}>
      <Tag color={COULEUR_DECISION[a.decision] ?? 'default'}>
        {cible} · {a.action}
        {v} · {a.decision}
      </Tag>
    </Tooltip>
  );
};

type Props = { automatisme?: string; choix?: boolean; hauteur?: number };

export const JournalTable: React.FC<Props> = ({ automatisme, choix, hauteur }) => {
  const { message } = App.useApp();
  const [lignes, setLignes] = useState<Execution[]>([]);
  const [charge, setCharge] = useState(false);
  const [auto, setAuto] = useState(true);
  const [limite, setLimite] = useState(100);
  const [filtre, setFiltre] = useState<string | undefined>(automatisme);
  const [ids, setIds] = useState<string[]>([]);

  const lire = useCallback(async () => {
    setCharge(true);
    try {
      setLignes(await api.journal({ automatisme: filtre, limite, details: true }));
    } catch (e) {
      message.error(`Journal : ${(e as Error).message}`);
    } finally {
      setCharge(false);
    }
  }, [filtre, limite, message]);

  useEffect(() => {
    lire();
  }, [lire]);

  useEffect(() => {
    if (!auto) return;
    const t = setInterval(lire, 10_000);
    return () => clearInterval(t);
  }, [auto, lire]);

  useEffect(() => {
    if (choix) api.automatismes().then((l) => setIds(l.automatismes.map((a) => a.id))).catch(() => {});
  }, [choix]);

  return (
    <div>
      <Space wrap className="hr-barre">
        {choix && (
          <Select
            allowClear
            placeholder="Tous les automatismes"
            style={{ minWidth: 260 }}
            value={filtre}
            onChange={(v) => {
              setFiltre(v);
              history.replaceState(null, '', v ? `#/journal?automatisme=${encodeURIComponent(v)}` : '#/journal');
            }}
            options={ids.map((i) => ({ value: i, label: i }))}
          />
        )}
        <Select
          value={limite}
          onChange={setLimite}
          options={[50, 100, 200, 500, 1000].map((n) => ({ value: n, label: `${n} dernières` }))}
        />
        <Button icon={<ReloadOutlined />} onClick={lire} loading={charge}>
          Relire
        </Button>
        <Space size={4}>
          <Switch size="small" checked={auto} onChange={setAuto} />
          <Typography.Text type="secondary">actualiser toutes les 10 s</Typography.Text>
        </Space>
      </Space>
      <Table<Execution>
        size="small"
        rowKey="id"
        loading={charge && lignes.length === 0}
        dataSource={lignes}
        pagination={{ pageSize: 50, hideOnSinglePage: true, showSizeChanger: false }}
        scroll={hauteur ? { y: hauteur } : undefined}
        locale={{ emptyText: <Empty description="Aucune exécution journalisée" /> }}
        expandable={{
          expandedRowRender: (e) => (
            <Descriptions size="small" column={1} bordered className="hr-details">
              <Descriptions.Item label="Déclencheur">
                <BlocJson valeur={e.declencheur} />
              </Descriptions.Item>
              <Descriptions.Item label="Actions et décisions">
                <BlocJson valeur={e.actions} />
              </Descriptions.Item>
              <Descriptions.Item label="Sortie du graphe">
                <BlocJson valeur={e.sortie} hauteur={260} />
              </Descriptions.Item>
              <Descriptions.Item label="Entrée du graphe">
                <BlocJson valeur={e.entree} hauteur={320} />
              </Descriptions.Item>
              {e.trace ? (
                <Descriptions.Item label="Trace de la table">
                  <BlocJson valeur={e.trace} hauteur={320} />
                </Descriptions.Item>
              ) : null}
            </Descriptions>
          ),
        }}
        columns={[
          { title: 'Date', dataIndex: 'ts', width: 150, render: (t: number) => date(t) },
          ...(filtre && !choix
            ? []
            : [
                {
                  title: 'Automatisme',
                  dataIndex: 'automatisme',
                  width: 180,
                  render: (a: string) => <a onClick={() => aller(`#/automatisme/${encodeURIComponent(a)}`)}>{a}</a>,
                },
              ]),
          {
            title: 'Mode',
            dataIndex: 'mode',
            width: 110,
            render: (m: string) => <Tag color={m === 'actif' ? 'green' : m === 'observation' ? 'blue' : 'default'}>{m}</Tag>,
          },
          { title: 'Déclencheur', dataIndex: 'declencheur', render: resumeDeclenchement },
          {
            title: 'Actions',
            dataIndex: 'actions',
            render: (a: ActionJugee[] | null) =>
              a?.length ? (
                <Space size={[0, 4]} wrap>
                  {a.map((x, i) => (
                    <TagAction key={i} a={x} />
                  ))}
                </Space>
              ) : (
                <Typography.Text type="secondary">aucune</Typography.Text>
              ),
          },
          {
            title: 'Note / erreur',
            render: (_: unknown, e: Execution) =>
              e.erreur ? <Typography.Text type="danger">{e.erreur}</Typography.Text> : (e.note ?? ''),
          },
          {
            title: 'Durée',
            dataIndex: 'duree_us',
            width: 90,
            align: 'right' as const,
            render: (d: number | null) => (d === null ? '' : d < 1000 ? `${d} µs` : `${(d / 1000).toFixed(1)} ms`),
          },
        ]}
      />
    </div>
  );
};
