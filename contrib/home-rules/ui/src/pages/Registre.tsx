// Registre des points du socle : chaque valeur d'un appareil avec son unité, son lieu, sa
// source, sa fraîcheur attendue et la qualité de sa dernière valeur ; exports CSV (registre,
// valeurs, historique d'une journée tiré de daly-bms-server).

import { DownloadOutlined, ReloadOutlined } from '@ant-design/icons';
import { Alert, Button, Checkbox, Input, Select, Space, Table, Tag, Tooltip, Typography } from 'antd';
import React, { useCallback, useEffect, useMemo, useState } from 'react';

import { aller } from '../App';
import { api } from '../api';
import { BadgeQualite, QUALITES, texteFraicheur, texteValeurPoint } from '../composants/Qualite';
import { nomLieu, useCatalogue } from '../contexte';
import type { PointSocle, Qualite, RegistreSocle, ValeurSocle } from '../types';

const PAS = [
  { value: 60, label: 'pas 1 min' },
  { value: 300, label: 'pas 5 min' },
  { value: 900, label: 'pas 15 min' },
];

const ORDRE_QUALITES: Qualite[] = ['mesuree', 'estimee', 'prevue', 'perimee', 'absente'];

function hier(): string {
  const d = new Date(Date.now() - 86_400_000);
  return `${d.getFullYear()}-${String(d.getMonth() + 1).padStart(2, '0')}-${String(d.getDate()).padStart(2, '0')}`;
}

export const PageRegistre: React.FC = () => {
  const { lieux } = useCatalogue();
  const [registre, setRegistre] = useState<RegistreSocle | null>(null);
  const [valeurs, setValeurs] = useState<Record<string, ValeurSocle>>({});
  const [erreur, setErreur] = useState<string | null>(null);
  const [recherche, setRecherche] = useState('');
  const [etiquettes, setEtiquettes] = useState<string[]>([]);
  const [services, setServices] = useState<string[]>([]);
  const [qualites, setQualites] = useState<Qualite[]>([]);
  const [historique, setHistorique] = useState(false);
  const [jour, setJour] = useState(hier);
  const [pas, setPas] = useState(60);

  const lireValeurs = useCallback(
    () =>
      api
        .socleValeurs()
        .then((r) => setValeurs(Object.fromEntries(r.valeurs.map((v) => [v.point, v]))))
        .catch((e) => setErreur((e as Error).message)),
    [],
  );

  const lire = useCallback(async () => {
    try {
      setRegistre(await api.socleRegistre());
      setErreur(null);
    } catch (e) {
      setErreur((e as Error).message);
    }
    await lireValeurs();
  }, [lireValeurs]);

  useEffect(() => {
    lire();
    const t = setInterval(lireValeurs, 15_000);
    return () => clearInterval(t);
  }, [lire, lireValeurs]);

  const points = useMemo(() => registre?.points ?? [], [registre]);
  const qualite = useCallback((p: PointSocle) => valeurs[p.id]?.qualite ?? 'absente', [valeurs]);

  const lignes = useMemo(() => {
    const r = recherche.trim().toLowerCase();
    return points.filter(
      (p) =>
        (!r || `${p.id} ${p.nom}`.toLowerCase().includes(r)) &&
        etiquettes.every((e) => p.etiquettes.includes(e)) &&
        (!services.length || services.includes(p.source.service)) &&
        (!qualites.length || qualites.includes(qualite(p))) &&
        (!historique || !!p.source.serie),
    );
  }, [points, recherche, etiquettes, services, qualites, historique, qualite]);

  const compte = useMemo(() => {
    const c: Partial<Record<Qualite, number>> = {};
    for (const p of points) c[qualite(p)] = (c[qualite(p)] ?? 0) + 1;
    return c;
  }, [points, qualite]);
  const toutesEtiquettes = useMemo(() => Array.from(new Set(points.flatMap((p) => p.etiquettes))).sort(), [points]);
  const tousServices = useMemo(() => Array.from(new Set(points.map((p) => p.source.service))).sort(), [points]);

  // Exports : la sélection affichée si un filtre est actif, sinon tout.
  const filtre = lignes.length !== points.length;
  const avecSerie = lignes.filter((p) => p.source.serie);
  const selection = (liste: PointSocle[]) =>
    filtre ? `&points=${encodeURIComponent(liste.map((p) => p.id).join(','))}` : '';
  const lienRegistre = `/api/v1/socle/registre?format=csv${selection(lignes)}`;
  const lienValeurs = `/api/v1/socle/valeurs?format=csv${selection(lignes)}`;
  const lienExport = `/api/v1/socle/export?format=csv&jour=${jour}&pas_s=${pas}${selection(avecSerie)}`;

  return (
    <>
      <Typography.Paragraph type="secondary">
        Chaque valeur d’un appareil est un <b>point</b> : identifiant <code>appareil/clé</code>, unité, lieu, source,
        fraîcheur attendue et, s’il est commandable, le seul service qui le commande. La <b>qualité</b> dit si la
        dernière valeur est à jour : un point publié <i>au changement</i> (Matter) n’est jugé que sur la disponibilité
        de sa passerelle. L’historique exporté vient de daly-bms-server, pour les points qui ont une série.
      </Typography.Paragraph>
      {erreur && <Alert type="error" showIcon className="hr-barre" message={`Registre : ${erreur}`} />}
      <Space wrap className="hr-barre">
        {ORDRE_QUALITES.filter((q) => compte[q]).map((q) => (
          <Tag
            key={q}
            color={QUALITES[q].couleur}
            style={{ cursor: 'pointer' }}
            onClick={() => setQualites(qualites.length === 1 && qualites[0] === q ? [] : [q])}
          >
            {QUALITES[q].libelle} : {compte[q]}
          </Tag>
        ))}
        <Typography.Text type="secondary">
          {points.length} point(s), {points.filter((p) => p.source.serie).length} avec historique
        </Typography.Text>
      </Space>
      <Space wrap className="hr-barre">
        <Input.Search
          placeholder="Nom ou identifiant"
          allowClear
          onChange={(e) => setRecherche(e.target.value)}
          style={{ width: 240 }}
        />
        <Select
          mode="multiple"
          allowClear
          placeholder="Étiquettes (toutes)"
          style={{ minWidth: 200 }}
          value={etiquettes}
          onChange={setEtiquettes}
          options={toutesEtiquettes.map((e) => ({ value: e, label: e }))}
        />
        <Select
          mode="multiple"
          allowClear
          placeholder="Tous les services"
          style={{ minWidth: 200 }}
          value={services}
          onChange={setServices}
          options={tousServices.map((s) => ({ value: s, label: s }))}
        />
        <Select
          mode="multiple"
          allowClear
          placeholder="Toutes qualités"
          style={{ minWidth: 170 }}
          value={qualites}
          onChange={setQualites}
          options={ORDRE_QUALITES.map((q) => ({ value: q, label: QUALITES[q].libelle }))}
        />
        <Checkbox checked={historique} onChange={(e) => setHistorique(e.target.checked)}>
          avec historique
        </Checkbox>
        <Button icon={<ReloadOutlined />} onClick={lire}>
          Relire
        </Button>
        <Typography.Text type="secondary">{lignes.length} affiché(s)</Typography.Text>
      </Space>
      <Space wrap className="hr-barre">
        <Button icon={<DownloadOutlined />} href={lienRegistre}>
          Registre (CSV)
        </Button>
        <Button icon={<DownloadOutlined />} href={lienValeurs}>
          Valeurs actuelles (CSV)
        </Button>
        <Space.Compact>
          <Input type="date" value={jour} onChange={(e) => setJour(e.target.value)} style={{ width: 150 }} />
          <Select value={pas} onChange={setPas} options={PAS} style={{ width: 120 }} />
          <Button icon={<DownloadOutlined />} href={lienExport} disabled={!jour || !avecSerie.length}>
            Historique du jour (CSV, {avecSerie.length} point(s))
          </Button>
        </Space.Compact>
      </Space>
      <Table<PointSocle>
        size="small"
        rowKey="id"
        dataSource={lignes}
        loading={!registre && !erreur}
        pagination={{ defaultPageSize: 100, showSizeChanger: true, pageSizeOptions: [50, 100, 200, 500] }}
        rowClassName={() => 'hr-ligne-cliquable'}
        onRow={(p) => ({ onClick: () => aller(`#/appareils?appareil=${encodeURIComponent(p.objet)}`) })}
        columns={[
          {
            title: 'Point',
            render: (_, p) => (
              <Space direction="vertical" size={0}>
                <span>{p.nom}</span>
                <Typography.Text type="secondary" className="hr-petit">
                  {p.id}
                </Typography.Text>
              </Space>
            ),
          },
          {
            title: 'Valeur',
            width: 200,
            render: (_, p) => (
              <Typography.Text ellipsis style={{ maxWidth: 190 }} className="hr-valeur-composant">
                {texteValeurPoint(p, valeurs[p.id]?.valeur)}
              </Typography.Text>
            ),
          },
          { title: 'Qualité', width: 100, render: (_, p) => <BadgeQualite v={valeurs[p.id]} p={p} /> },
          {
            title: 'Lieu',
            width: 170,
            render: (_, p) =>
              p.lieu ? nomLieu(lieux, p.lieu) : <Typography.Text type="secondary">aucun</Typography.Text>,
          },
          {
            title: 'Étiquettes',
            width: 220,
            render: (_, p) => (
              <Space size={[2, 2]} wrap>
                {p.etiquettes.map((e) => (
                  <Tag key={e} bordered={false} style={{ marginInlineEnd: 0 }}>
                    {e}
                  </Tag>
                ))}
              </Space>
            ),
          },
          {
            title: 'Source',
            width: 190,
            render: (_, p) => (
              <Space size={4} wrap>
                <Tooltip
                  title={[p.source.sujet, p.source.pointeur].filter(Boolean).join(' ') || 'calculé par le service'}
                >
                  <span>{p.source.service}</span>
                </Tooltip>
                {p.source.serie && (
                  <Tooltip title={`historique : ${p.source.serie}`}>
                    <Tag color="geekblue" style={{ marginInlineEnd: 0 }}>
                      historique
                    </Tag>
                  </Tooltip>
                )}
              </Space>
            ),
          },
          { title: 'Fraîcheur', width: 120, render: (_, p) => texteFraicheur(p) },
          {
            title: 'Commande',
            width: 190,
            render: (_, p) =>
              p.commande ? (
                <Space size={2} wrap>
                  <Tooltip title={p.commande.actions?.length ? `actions : ${p.commande.actions.join(', ')}` : 'la valeur elle-même'}>
                    <Tag color="green">{p.commande.proprietaire}</Tag>
                  </Tooltip>
                  {p.commande.protege && <Tag color="gold">protégé</Tag>}
                </Space>
              ) : (
                <Typography.Text type="secondary">lecture seule</Typography.Text>
              ),
          },
        ]}
      />
    </>
  );
};
