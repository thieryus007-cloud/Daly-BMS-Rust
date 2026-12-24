// Changements : qui a changé quoi, quand, et comment revenir en arrière. Lit les événements
// « changement » du collecteur (automatismes, réglages des appareils, règles d'alerte, lieux,
// déploiements), de tous les services, avec leur diff et leur procédure de retour.

import { ReloadOutlined } from '@ant-design/icons';
import { Alert, Button, Input, Select, Space, Table, Tag, Tooltip, Typography } from 'antd';
import React, { useCallback, useEffect, useMemo, useState } from 'react';

import { aller } from '../App';
import { api } from '../api';
import type { EvenementSocle } from '../types';

const PERIODES = [
  { value: 1, label: '24 heures' },
  { value: 7, label: '7 jours' },
  { value: 30, label: '30 jours' },
  { value: 90, label: '90 jours' },
];

const DOMAINES: Record<string, string> = {
  automatisme: 'Automatisme',
  regle_alerte: "Règle d'alerte",
  configuration: 'Réglage',
  firmware: 'Firmware',
  deploiement: 'Déploiement',
  lieux: 'Lieux',
};

const AUTEURS: Record<string, string> = {
  utilisateur: 'Utilisateur',
  ia: 'IA',
  deploiement: 'Déploiement',
  service: 'Service',
};

const COULEUR_ETAT: Record<string, string> = { actif: 'green', observation: 'blue', inactif: 'default' };

const quand = (ts: number) =>
  new Date(ts).toLocaleString('fr-FR', { dateStyle: 'short', timeStyle: 'medium' });

/** Lien vers la fiche de ce qui a changé, quand elle existe dans cette interface. */
function lien(e: EvenementSocle): string | null {
  const c = e.changement;
  if (c?.domaine === 'automatisme' && e.source === 'home-rules') return `#/automatisme/${encodeURIComponent(c.cible)}`;
  if (c?.domaine === 'lieux') return '#/appareils/lieux';
  if (e.appareil) return `#/appareils?appareil=${encodeURIComponent(e.appareil)}`;
  return null;
}

const options = (valeurs: string[], noms: Record<string, string> = {}) =>
  valeurs.map((v) => ({ value: v, label: noms[v] ?? v }));

export const Changements: React.FC = () => {
  const [jours, setJours] = useState(7);
  const [evenements, setEvenements] = useState<EvenementSocle[]>([]);
  const [erreur, setErreur] = useState<string | null>(null);
  const [charge, setCharge] = useState(false);
  const [sources, setSources] = useState<string[]>([]);
  const [domaines, setDomaines] = useState<string[]>([]);
  const [auteurs, setAuteurs] = useState<string[]>([]);
  const [texte, setTexte] = useState('');

  const lire = useCallback(async () => {
    setCharge(true);
    try {
      const fin = Date.now() + 60_000;
      const r = await api.socleChangements({ debut: fin - jours * 86_400_000, fin });
      setEvenements(r.evenements.filter((e) => e.changement));
      setErreur(null);
    } catch (e) {
      setErreur((e as Error).message);
    } finally {
      setCharge(false);
    }
  }, [jours]);

  useEffect(() => {
    lire();
    const t = setInterval(lire, 30_000);
    return () => clearInterval(t);
  }, [lire]);

  const presents = useMemo(() => {
    const s = new Set<string>();
    const d = new Set<string>();
    const a = new Set<string>();
    for (const e of evenements) {
      s.add(e.source);
      d.add(e.changement!.domaine);
      a.add(e.changement!.auteur);
    }
    return { sources: [...s].sort(), domaines: [...d].sort(), auteurs: [...a].sort() };
  }, [evenements]);

  const lignes = useMemo(() => {
    const t = texte.trim().toLowerCase();
    return evenements.filter((e) => {
      const c = e.changement!;
      return (
        (!sources.length || sources.includes(e.source)) &&
        (!domaines.length || domaines.includes(c.domaine)) &&
        (!auteurs.length || auteurs.includes(c.auteur)) &&
        (!t || `${c.resume} ${c.cible} ${c.par ?? ''} ${e.appareil ?? ''} ${c.diff ?? ''}`.toLowerCase().includes(t))
      );
    });
  }, [evenements, sources, domaines, auteurs, texte]);

  return (
    <div className="hr-cadre">
      <Space wrap style={{ marginBottom: 12 }}>
        <Typography.Title level={4} style={{ margin: 0 }}>
          Changements
        </Typography.Title>
        <Select value={jours} onChange={setJours} options={PERIODES} style={{ width: 120 }} />
        <Select
          mode="multiple"
          allowClear
          placeholder="Source"
          value={sources}
          onChange={setSources}
          options={options(presents.sources)}
          style={{ minWidth: 160 }}
        />
        <Select
          mode="multiple"
          allowClear
          placeholder="Domaine"
          value={domaines}
          onChange={setDomaines}
          options={options(presents.domaines, DOMAINES)}
          style={{ minWidth: 160 }}
        />
        <Select
          mode="multiple"
          allowClear
          placeholder="Auteur"
          value={auteurs}
          onChange={setAuteurs}
          options={options(presents.auteurs, AUTEURS)}
          style={{ minWidth: 140 }}
        />
        <Input.Search
          allowClear
          placeholder="Résumé, cible, auteur, diff…"
          value={texte}
          onChange={(e) => setTexte(e.target.value)}
          style={{ width: 260 }}
        />
        <Button icon={<ReloadOutlined />} onClick={lire} loading={charge} />
        <Typography.Text type="secondary" className="hr-petit">
          {lignes.length} / {evenements.length} changement(s)
        </Typography.Text>
      </Space>
      {erreur && <Alert type="error" showIcon message={erreur} style={{ marginBottom: 12 }} />}
      <Table<EvenementSocle>
        rowKey="id"
        size="small"
        dataSource={lignes}
        pagination={{ pageSize: 50, showSizeChanger: false }}
        expandable={{
          rowExpandable: (e) => !!(e.changement?.diff || e.changement?.retour),
          expandedRowRender: (e) => (
            <div>
              {e.changement?.retour && (
                <Typography.Paragraph style={{ marginBottom: 8 }}>
                  <b>Revenir en arrière :</b> {e.changement.retour}
                </Typography.Paragraph>
              )}
              {e.changement?.diff && <pre className="hr-diff">{e.changement.diff}</pre>}
            </div>
          ),
        }}
        columns={[
          { title: 'Quand', dataIndex: 'ts', width: 150, render: (ts: number) => quand(ts) },
          { title: 'Source', dataIndex: 'source', width: 130, render: (s: string) => <Tag>{s}</Tag> },
          {
            title: 'Domaine',
            width: 120,
            render: (_, e) => DOMAINES[e.changement!.domaine] ?? e.changement!.domaine,
          },
          {
            title: 'Cible',
            width: 200,
            render: (_, e) => {
              const l = lien(e);
              const nom = e.appareil ?? e.changement!.cible;
              return l ? <a onClick={() => aller(l)}>{nom}</a> : nom;
            },
          },
          { title: 'Résumé', render: (_, e) => e.changement!.resume },
          {
            title: 'Auteur',
            width: 220,
            render: (_, e) => {
              const c = e.changement!;
              return (
                <Tooltip title={c.par}>
                  <span>
                    {AUTEURS[c.auteur] ?? c.auteur}
                    {c.par && (
                      <Typography.Text type="secondary" className="hr-petit">
                        {' '}
                        · {c.par.length > 40 ? `${c.par.slice(0, 40)}…` : c.par}
                      </Typography.Text>
                    )}
                  </span>
                </Tooltip>
              );
            },
          },
          {
            title: 'Versions',
            width: 150,
            render: (_, e) => {
              const c = e.changement!;
              return (
                <span className="hr-petit">
                  {c.version_avant ? `${c.version_avant} → ` : ''}
                  {c.version_apres}
                </span>
              );
            },
          },
          {
            title: 'État après',
            width: 100,
            render: (_, e) => {
              const s = e.changement!.etat_apres;
              return s ? <Tag color={COULEUR_ETAT[s]}>{s}</Tag> : null;
            },
          },
        ]}
      />
    </div>
  );
};
