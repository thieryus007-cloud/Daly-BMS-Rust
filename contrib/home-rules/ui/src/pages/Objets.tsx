import { ReloadOutlined } from '@ant-design/icons';
import { Badge, Button, Input, Select, Space, Table, Tag, Tooltip, Typography } from 'antd';
import React, { useMemo, useState } from 'react';

import { BlocJson } from '../composants/JournalTable';
import { SelecteurLieu } from '../composants/SelecteurLieu';
import { nomLieu, useCatalogue } from '../contexte';
import { duree, genre, GENRES } from '../outils';
import type { Objet } from '../types';

/** Quelques valeurs parlantes selon le genre. */
export function resumeEtat(o: Objet): string {
  const e = o.etat;
  const p: string[] = [];
  if (typeof e.on === 'boolean') p.push(e.on ? 'allumé' : 'éteint');
  if (typeof e.brightness_pct === 'number' && e.on) p.push(`${Math.round(e.brightness_pct)} %`);
  if (typeof e.color_temp_k === 'number' && e.on && e.color_mode === 'ct') p.push(`${Math.round(e.color_temp_k)} K`);
  if (typeof e.power_w === 'number') p.push(`${e.power_w} W`);
  if (typeof e.occupied === 'boolean') p.push(e.occupied ? 'présence' : 'personne');
  if (typeof e.illuminance_lx === 'number') p.push(`${e.illuminance_lx} lx`);
  if (typeof e.contact === 'boolean') p.push(e.contact ? 'fermé' : 'ouvert');
  if (typeof e.temperature_c === 'number') p.push(`${e.temperature_c} °C`);
  else if (typeof e.temperature === 'number') p.push(`${e.temperature} °C`);
  if (typeof e.humidity_pct === 'number') p.push(`${e.humidity_pct} %HR`);
  if (typeof e.battery_pct === 'number') p.push(`🔋 ${Math.round(e.battery_pct)} %`);
  else if (typeof e.battery === 'number') p.push(`🔋 ${e.battery} %`);
  return p.join(' · ');
}

export const PageObjets: React.FC = () => {
  const { objets, lieux, recharger, enregistrerLieux } = useCatalogue();
  const [recherche, setRecherche] = useState('');
  const [genres, setGenres] = useState<string[]>([]);
  const [lieu, setLieu] = useState<string | undefined>();
  const [occupe, setOccupe] = useState<string | null>(null);

  const lignes = useMemo(
    () =>
      objets
        .filter((o) => !genres.length || genres.includes(o.genre))
        .filter(
          (o) =>
            !lieu ||
            (lieu === '__aucun' ? !o.etat.lieu : o.etat.lieu === lieu || o.etat.etage === lieu),
        )
        .filter((o) => `${o.nom} ${o.id}`.toLowerCase().includes(recherche.toLowerCase()))
        .sort((a, b) => a.genre.localeCompare(b.genre) || a.nom.localeCompare(b.nom, 'fr')),
    [objets, genres, lieu, recherche],
  );

  const affecter = async (o: Objet, zone?: string) => {
    setOccupe(o.id);
    const affectations = { ...lieux.affectations };
    if (zone) affectations[o.id] = zone;
    else delete affectations[o.id];
    await enregistrerLieux({ ...lieux, affectations });
    setOccupe(null);
  };

  const presents = Array.from(new Set(objets.map((o) => o.genre)));

  return (
    <div className="hr-cadre">
      <Typography.Title level={4}>Objets</Typography.Title>
      <Typography.Paragraph type="secondary">
        Appareils connus du service, tirés des passerelles (Matter, BLE). Seuls les objets <b>commandables</b> (liste
        « proprietaire » de <code>/etc/home-rules/config.toml</code>) peuvent recevoir une commande ; les objets{' '}
        <b>protégés</b> ne sont jamais éteints par un automatisme. Le lieu se choisit ici ou dans « Lieux ».
      </Typography.Paragraph>
      <Space wrap className="hr-barre">
        <Input.Search placeholder="Nom ou identifiant" allowClear onChange={(e) => setRecherche(e.target.value)} style={{ width: 240 }} />
        <Select
          mode="multiple"
          allowClear
          placeholder="Tous les genres"
          style={{ minWidth: 220 }}
          value={genres}
          onChange={setGenres}
          options={presents.map((g) => ({ value: g, label: `${genre(g).icone} ${GENRES[g]?.nom ?? g}` }))}
        />
        <Select
          allowClear
          placeholder="Tous les lieux"
          style={{ minWidth: 200 }}
          value={lieu}
          onChange={setLieu}
          options={[
            { value: '__aucun', label: 'Sans lieu' },
            ...[...lieux.etages].sort((a, b) => b.niveau - a.niveau).map((e) => ({ value: e.id, label: `▤ ${e.nom}` })),
            ...lieux.zones.map((z) => ({ value: z.id, label: z.nom })),
          ]}
        />
        <Button icon={<ReloadOutlined />} onClick={recharger}>
          Relire
        </Button>
        <Typography.Text type="secondary">{lignes.length} objet(s)</Typography.Text>
      </Space>
      <Table<Objet>
        size="small"
        rowKey="id"
        dataSource={lignes}
        pagination={false}
        expandable={{ expandedRowRender: (o) => <BlocJson valeur={o.etat} hauteur={360} /> }}
        columns={[
          {
            title: 'Objet',
            render: (_, o) => (
              <Space direction="vertical" size={0}>
                <span>
                  {genre(o.genre).icone} {o.nom}
                </span>
                <Typography.Text type="secondary" className="hr-petit" copyable={{ text: o.id }}>
                  {o.id}
                </Typography.Text>
              </Space>
            ),
          },
          { title: 'Genre', dataIndex: 'genre', width: 110, render: (g: string) => GENRES[g]?.nom ?? g },
          {
            title: 'Lieu',
            width: 230,
            render: (_, o) => (
              <SelecteurLieu
                lieux={lieux}
                size="small"
                value={lieux.affectations[o.id]}
                disabled={occupe === o.id}
                onChange={(z) => affecter(o, z)}
                style={{ width: 210 }}
              />
            ),
          },
          { title: 'État', render: (_, o) => resumeEtat(o) },
          {
            title: 'Disponible',
            width: 120,
            render: (_, o) => (
              <Tooltip title={`dernière valeur il y a ${duree(o.etat.age_s ?? 0)}`}>
                <Badge status={o.etat.disponible ? 'success' : 'error'} text={o.etat.disponible ? 'oui' : 'non'} />
              </Tooltip>
            ),
          },
          {
            title: 'Pilotage',
            width: 170,
            render: (_, o) => (
              <Space size={2}>
                {o.commandable ? <Tag color="green">commandable</Tag> : <Tag>lecture seule</Tag>}
                {o.protege && (
                  <Tooltip title="Jamais éteint par un automatisme (off et toggle refusés)">
                    <Tag color="gold">protégé</Tag>
                  </Tooltip>
                )}
              </Space>
            ),
          },
          {
            title: 'Étage',
            width: 120,
            render: (_, o) => <Typography.Text type="secondary">{nomLieu(lieux, o.etat.etage)}</Typography.Text>,
          },
        ]}
      />
    </div>
  );
};
