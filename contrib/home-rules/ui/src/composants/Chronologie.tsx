// Chronologie d'un appareil : événements d'une journée (décisions, commandes, relectures,
// changements de réglage avec leur origine, disponibilité) et explication d'un instant
// (état de la règle, dernières décision, commande, relecture et changement à cet instant).
// Source : santuario-collecteur, relayé par le service (lecture seule).

import { ReloadOutlined } from '@ant-design/icons';
import { Alert, Button, Descriptions, Input, Space, Table, Tag, Typography } from 'antd';
import React, { useCallback, useEffect, useState } from 'react';

import { api } from '../api';
import type { EvenementSocle, ExplicationSocle } from '../types';
import { CourbesAppareil } from './CourbesAppareil';
import { BlocJson } from './JournalTable';

const TYPES: Record<string, { nom: string; couleur: string }> = {
  decision: { nom: 'décision', couleur: 'blue' },
  commande: { nom: 'commande', couleur: 'purple' },
  relecture: { nom: 'relecture', couleur: 'green' },
  changement: { nom: 'réglage', couleur: 'gold' },
  note: { nom: 'état', couleur: 'default' },
  disponibilite: { nom: 'disponibilité', couleur: 'cyan' },
};

const SOURCES: Record<string, string> = {
  'energy-manager': 'règle (energy-manager)',
  'home-rules': 'home-rules',
  'daly-bms-server': 'page ou API',
  collecteur: 'collecteur',
  'toshiba-suzumi-rs': 'unité',
};

const deux = (n: number) => String(n).padStart(2, '0');
const jourLocal = (d = new Date()) => `${d.getFullYear()}-${deux(d.getMonth() + 1)}-${deux(d.getDate())}`;
const heure = (ts: number) => new Date(ts).toLocaleTimeString('fr-FR');
const dateHeure = (ts: number) => new Date(ts).toLocaleString('fr-FR');
const court = (id: string) => id.split('-').slice(-2).join('-');

/** Bornes locales `[minuit, minuit suivant[` d'un jour `AAAA-MM-JJ` (heure d'été comprise). */
function bornes(jour: string): [number, number] {
  const [a, m, j] = jour.split('-').map(Number);
  return [new Date(a, m - 1, j).getTime(), new Date(a, m - 1, j + 1).getTime()];
}

const TagType: React.FC<{ e: EvenementSocle }> = ({ e }) => {
  const t = TYPES[e.type] ?? { nom: e.type.replace('_', ' '), couleur: e.type.startsWith('alarme') ? 'red' : 'default' };
  return <Tag color={t.couleur}>{t.nom}</Tag>;
};

const Conformite: React.FC<{ e: EvenementSocle }> = ({ e }) => {
  if (e.type !== 'relecture' || typeof e.donnees?.conforme !== 'boolean') return null;
  return e.donnees.conforme ? <Tag color="success">conforme</Tag> : <Tag color="error">non conforme</Tag>;
};

const Detail: React.FC<{ e: EvenementSocle }> = ({ e }) => (
  <Space direction="vertical" size={4} style={{ width: '100%' }}>
    {e.changement && (
      <>
        <Typography.Text className="hr-petit">
          Auteur : {e.changement.auteur}
          {e.changement.par ? ` — ${e.changement.par}` : ''}
          {e.changement.etat_apres ? ` · règle ${e.changement.etat_apres} après le changement` : ''}
        </Typography.Text>
        {e.changement.diff && <pre className="hr-json">{e.changement.diff}</pre>}
        {e.changement.retour && <Typography.Text type="secondary" className="hr-petit">Retour : {e.changement.retour}</Typography.Text>}
      </>
    )}
    {e.trace && (
      <Typography.Text type="secondary" className="hr-petit">
        Trace {e.trace.id} (étape {e.trace.etape})
      </Typography.Text>
    )}
    {e.donnees && <BlocJson valeur={e.donnees} hauteur={180} />}
  </Space>
);

const LIGNES: [string, string][] = [
  ['etat_regle', 'État de la règle'],
  ['decision_regle', 'Dernière décision de la règle'],
  ['decision_home_rules', 'Décision de home-rules'],
  ['changement', 'Dernier changement de réglage'],
  ['commande', 'Dernière commande'],
  ['relecture', 'Dernière relecture'],
  ['disponibilite', 'Disponibilité'],
];

const Explication: React.FC<{ x: ExplicationSocle }> = ({ x }) => {
  const anomalies = x.traces.flatMap((t) => t.anomalies ?? []);
  const avantJournal = x.journal_depuis != null && x.instant < x.journal_depuis;
  return (
    <Space direction="vertical" size="small" style={{ width: '100%' }}>
      {avantJournal && (
        <Alert
          type="info"
          showIcon
          message={`Le journal commence le ${dateHeure(x.journal_depuis!)} : rien n'est connu avant.`}
        />
      )}
      <Descriptions size="small" column={1} bordered>
        {LIGNES.map(([cle, titre]) => {
          const e = x.contexte[cle];
          return (
            <Descriptions.Item key={cle} label={titre}>
              {e ? (
                <Space direction="vertical" size={0}>
                  <span>
                    {e.message} <Conformite e={e} />
                  </span>
                  <Typography.Text type="secondary" className="hr-petit">
                    {dateHeure(e.ts)} · {SOURCES[e.source] ?? e.source}
                  </Typography.Text>
                </Space>
              ) : (
                <Typography.Text type="secondary">rien avant cet instant</Typography.Text>
              )}
            </Descriptions.Item>
          );
        })}
        <Descriptions.Item label="Traces autour de l'instant">
          {x.traces.length} trace(s) entre {heure(x.fenetre.debut)} et {heure(x.fenetre.fin)}
          {anomalies.length > 0 && (
            <>
              {' '}
              <Tag color="error">{[...new Set(anomalies)].join(', ').replace(/_/g, ' ')}</Tag>
            </>
          )}
        </Descriptions.Item>
      </Descriptions>
    </Space>
  );
};

export const Chronologie: React.FC<{ appareil: string }> = ({ appareil }) => {
  const [jour, setJour] = useState(jourLocal());
  const [evts, setEvts] = useState<EvenementSocle[] | null>(null);
  const [erreur, setErreur] = useState<string>();
  const [instant, setInstant] = useState('03:00');
  const [expl, setExpl] = useState<ExplicationSocle | null>(null);
  const [erreurExpl, setErreurExpl] = useState<string>();

  const charger = useCallback(() => {
    const [debut, fin] = bornes(jour);
    setEvts(null);
    setErreur(undefined);
    api
      .socleEvenements({ appareil, debut, fin })
      .then((r) => setEvts(r.evenements))
      .catch((e) => {
        setEvts([]);
        setErreur((e as Error).message);
      });
  }, [appareil, jour]);
  useEffect(charger, [charger]);

  const expliquerA = (ts: number) => {
    setErreurExpl(undefined);
    api
      .socleTraces({ appareil, instant: ts })
      .then(setExpl)
      .catch((e) => {
        setExpl(null);
        setErreurExpl((e as Error).message);
      });
  };
  const expliquer = () => {
    const [a, m, j] = jour.split('-').map(Number);
    const [h, mn] = instant.split(':').map(Number);
    expliquerA(new Date(a, m - 1, j, h, mn).getTime());
  };
  // Clic dans une courbe : l'instant cliqué, à la minute.
  const expliquerClic = (ts: number) => {
    const d = new Date(ts);
    setInstant(`${deux(d.getHours())}:${deux(d.getMinutes())}`);
    expliquerA(Math.floor(ts / 60_000) * 60_000);
  };
  const [debutJour, finJour] = bornes(jour);

  return (
    <Space direction="vertical" size="small" style={{ width: '100%' }}>
      <Typography.Title level={5} style={{ margin: 0 }}>
        Chronologie
      </Typography.Title>
      <Space wrap>
        <Input type="date" value={jour} onChange={(e) => e.target.value && setJour(e.target.value)} style={{ width: 160 }} />
        <Button icon={<ReloadOutlined />} onClick={charger}>
          Relire
        </Button>
        <Typography.Text type="secondary">{evts ? `${evts.length} événement(s)` : ''}</Typography.Text>
      </Space>
      {erreur && <Alert type="warning" showIcon message={erreur} />}
      <CourbesAppareil
        appareil={appareil}
        debut={debutJour}
        fin={finJour}
        jour={jour}
        evenements={evts}
        surInstant={expliquerClic}
      />
      <Table<EvenementSocle>
        size="small"
        rowKey={(e) => `${e.source}/${e.id}`}
        dataSource={evts ?? []}
        loading={evts === null}
        pagination={{ pageSize: 50, hideOnSinglePage: true, showSizeChanger: false }}
        locale={{ emptyText: 'aucun événement ce jour-là (journal tenu depuis la mise en service du collecteur)' }}
        expandable={{
          expandedRowRender: (e) => <Detail e={e} />,
          rowExpandable: (e) => !!(e.changement || e.donnees || e.trace),
        }}
        columns={[
          { title: 'Heure', width: 82, render: (_, e) => heure(e.ts) },
          { title: 'Quoi', width: 110, render: (_, e) => <TagType e={e} /> },
          {
            title: 'Détail',
            render: (_, e) => (
              <Space direction="vertical" size={0}>
                <span>
                  {e.message} <Conformite e={e} />
                </span>
                <Typography.Text type="secondary" className="hr-petit">
                  {SOURCES[e.source] ?? e.source}
                  {e.trace ? ` · trace ${court(e.trace.id)}` : ''}
                </Typography.Text>
              </Space>
            ),
          },
        ]}
      />
      <Typography.Title level={5} style={{ margin: 0 }}>
        Pourquoi, à un instant donné ?
      </Typography.Title>
      <Space wrap>
        <Input type="time" value={instant} onChange={(e) => e.target.value && setInstant(e.target.value)} style={{ width: 120 }} />
        <Typography.Text type="secondary">le {jour.split('-').reverse().join('/')}</Typography.Text>
        <Button onClick={expliquer}>Expliquer</Button>
      </Space>
      {erreurExpl && <Alert type="warning" showIcon message={erreurExpl} />}
      {expl && <Explication x={expl} />}
    </Space>
  );
};
