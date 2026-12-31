// Appareils : un objet du catalogue (nœud Matter, capteur BLE, sujet MQTT) est un appareil.
// Ses composants sont les valeurs de son état ; son nom et son lieu se choisissent dans sa fiche,
// comme à l'ajout d'un appareil dans Home Assistant. L'onglet « Lieux » gère étages et pièces.

import { PlusOutlined, ReloadOutlined } from '@ant-design/icons';
import {
  Alert,
  Badge,
  Button,
  Checkbox,
  Descriptions,
  Drawer,
  Input,
  Radio,
  Select,
  Space,
  Table,
  Tabs,
  Tag,
  Tooltip,
  Typography,
} from 'antd';
import React, { useEffect, useMemo, useState } from 'react';

import { aller } from '../App';
import { api } from '../api';
import { Chronologie } from '../composants/Chronologie';
import { AvecGenre } from '../composants/Icone';
import { BlocJson } from '../composants/JournalTable';
import { BadgeQualite, libelle, texteValeurPoint } from '../composants/Qualite';
import { SelecteurLieu } from '../composants/SelecteurLieu';
import { nomLieu, useCatalogue } from '../contexte';
import { resumeEtat } from '../etat';
import { COULEUR_ETAT, duree, estDepart, GENRES, texteValeur } from '../outils';
import type { FicheAut, Lieux, Objet, PointSocle, ValeurSocle } from '../types';
import { definitif, PageLieux, provisoire } from './Lieux';
import { PageRegistre } from './Registre';

/** Valeurs d'état ajoutées par le service (lieu, fraîcheur) : pas des composants de l'appareil. */
const HORS_COMPOSANTS = new Set(['id', 'nom', 'genre', 'disponible', 'age_s', 'lieu', 'etage']);
const composants = (o: Objet) => Object.keys(o.etat).filter((k) => !HORS_COMPOSANTS.has(k));

const lienAut = (a: FicheAut) =>
  a.genre === 'programme'
    ? `/programmes/?id=${encodeURIComponent(a.id)}`
    : `#/automatisme/${encodeURIComponent(a.id)}`;

const ouvrir = (id?: string) => aller(id ? `#/appareils?appareil=${encodeURIComponent(id)}` : '#/appareils');

/** Lieu lisible : « Cuisine · Rez-de-chaussée ». */
const texteLieu = (l: Lieux, o: Objet) =>
  o.etat.lieu ? [nomLieu(l, o.etat.lieu), o.etat.etage && nomLieu(l, o.etat.etage)].filter(Boolean).join(' · ') : '';

const Pilotage: React.FC<{ o: Objet }> = ({ o }) => (
  <Space size={2}>
    {o.commandable ? <Tag color="green">commandable</Tag> : <Tag>lecture seule</Tag>}
    {o.protege && (
      <Tooltip title="Jamais éteint par un automatisme (off et toggle refusés)">
        <Tag color="gold">protégé</Tag>
      </Tooltip>
    )}
  </Space>
);

const Disponible: React.FC<{ o: Objet }> = ({ o }) => (
  <Tooltip title={`dernière valeur il y a ${duree(o.etat.age_s ?? 0)}`}>
    <Badge status={o.etat.disponible ? 'success' : 'error'} text={o.etat.disponible ? 'oui' : 'non'} />
  </Tooltip>
);

/** Points du registre d'un appareil (par clé) et leurs valeurs qualifiées, relus avec le catalogue. */
function usePoints(o: Objet) {
  const [r, setR] = useState<{ points: Record<string, PointSocle>; valeurs: Record<string, ValeurSocle> } | null>(null);
  useEffect(() => {
    let fini = false;
    Promise.all([api.socleRegistre({ objet: o.id }), api.socleValeurs({ objet: o.id })])
      .then(([reg, rel]) => {
        if (!fini)
          setR({
            points: Object.fromEntries(reg.points.map((p) => [p.cle, p])),
            valeurs: Object.fromEntries(rel.valeurs.map((v) => [v.point, v])),
          });
      })
      .catch(() => {});
    return () => {
      fini = true;
    };
  }, [o]);
  return r;
}

/** Fiche d'un appareil : nom et lieu (avec création d'une pièce sur place), composants, automatismes,
 * chronologie (événements et traces de décision du collecteur). */
const Fiche: React.FC<{ o: Objet; auts: FicheAut[] }> = ({ o, auts }) => {
  const { lieux, enregistrerLieux } = useCatalogue();
  const source = o.nom_source ?? o.nom;
  const [nom, setNom] = useState(lieux.noms?.[o.id] ?? '');
  const [zone, setZone] = useState<string | undefined>(lieux.affectations[o.id]);
  const [nouvelle, setNouvelle] = useState<{ nom: string; genre: 'piece' | 'exterieur'; etage?: string } | null>(null);
  const [enCours, setEnCours] = useState(false);
  const points = usePoints(o);
  // Prise que home-rules peut couper : délestage et marche sur surplus solaire (pré-liste).
  const prisePilotable = o.genre === 'prise' && o.commandable && !o.protege && !estDepart(o.id);
  const nonEssAvant = !!lieux.non_essentiels?.includes(o.id);
  const [nonEss, setNonEss] = useState(nonEssAvant);

  const nomPropre = nom.trim();
  const modifie =
    nomPropre !== (lieux.noms?.[o.id] ?? '') ||
    (zone ?? '') !== (lieux.affectations[o.id] ?? '') ||
    !!nouvelle ||
    nonEss !== nonEssAvant;
  const etagesTries = useMemo(() => [...lieux.etages].sort((a, b) => b.niveau - a.niveau), [lieux.etages]);

  const enregistrer = async () => {
    const noms = { ...(lieux.noms ?? {}) };
    if (nomPropre && nomPropre !== source) noms[o.id] = nomPropre;
    else delete noms[o.id];
    const affectations = { ...lieux.affectations };
    let zones = lieux.zones;
    let cible = zone;
    if (nouvelle) {
      cible = provisoire();
      zones = [
        ...zones,
        {
          id: cible,
          nom: nouvelle.nom.trim(),
          genre: nouvelle.genre,
          ...(nouvelle.genre === 'piece' && nouvelle.etage ? { etage: nouvelle.etage } : {}),
        },
      ];
    }
    if (cible) affectations[o.id] = cible;
    else delete affectations[o.id];
    const ne = new Set(lieux.non_essentiels ?? []);
    if (nonEss) ne.add(o.id);
    else ne.delete(o.id);
    const non_essentiels = [...ne].sort();
    setEnCours(true);
    const ok = await enregistrerLieux(definitif({ ...lieux, zones, affectations, noms, non_essentiels }), 'Appareil enregistré');
    setEnCours(false);
    if (ok) setNouvelle(null);
  };

  const utilisent = auts
    .map((a) => ({ a, roles: Object.entries(a.objets ?? {}).filter(([, v]) => v === o.id).map(([r]) => r) }))
    .filter((x) => x.roles.length);

  return (
    <Space direction="vertical" size="middle" style={{ width: '100%' }}>
      <Typography.Title level={5} style={{ margin: 0 }}>
        Nom et lieu
      </Typography.Title>
      <div className="hr-fiche-ligne">
        <span className="hr-fiche-ligne__etiquette">Nom</span>
        <Input
          value={nom}
          placeholder={source}
          onChange={(e) => setNom(e.target.value)}
          maxLength={80}
          allowClear
          style={{ maxWidth: 360 }}
        />
      </div>
      <Typography.Text type="secondary" className="hr-petit">
        Vide : nom donné par la passerelle (« {source} »).
      </Typography.Text>
      <div className="hr-fiche-ligne">
        <span className="hr-fiche-ligne__etiquette">Lieu</span>
        {nouvelle ? (
          <Space wrap>
            <Input
              autoFocus
              placeholder="Nom de la pièce"
              value={nouvelle.nom}
              onChange={(e) => setNouvelle({ ...nouvelle, nom: e.target.value })}
              style={{ width: 180 }}
            />
            <Radio.Group
              size="small"
              value={nouvelle.genre}
              onChange={(e) => setNouvelle({ ...nouvelle, genre: e.target.value })}
              options={[
                { value: 'piece', label: 'pièce' },
                { value: 'exterieur', label: 'extérieur' },
              ]}
              optionType="button"
            />
            {nouvelle.genre === 'piece' && (
              <Select
                allowClear
                size="small"
                placeholder="Sans étage"
                style={{ width: 160 }}
                value={nouvelle.etage}
                onChange={(v) => setNouvelle({ ...nouvelle, etage: v })}
                options={etagesTries.map((e) => ({ value: e.id, label: `▤ ${e.nom}` }))}
              />
            )}
            <Button size="small" onClick={() => setNouvelle(null)}>
              Annuler
            </Button>
          </Space>
        ) : (
          <Space wrap>
            <SelecteurLieu lieux={lieux} value={zone} onChange={setZone} style={{ width: 240 }} />
            <Button
              icon={<PlusOutlined />}
              onClick={() => setNouvelle({ nom: '', genre: 'piece', etage: etagesTries[0]?.id })}
            >
              Nouvelle pièce…
            </Button>
          </Space>
        )}
      </div>
      {prisePilotable && (
        <div className="hr-fiche-ligne">
          <span className="hr-fiche-ligne__etiquette">Usage</span>
          <Checkbox checked={nonEss} onChange={(e) => setNonEss(e.target.checked)}>
            Non essentielle{' '}
            <Typography.Text type="secondary" className="hr-petit">
              (proposée au délestage de nuit et à la marche sur surplus solaire, page Automatismes › Nouveau ›
              Besoin proposé)
            </Typography.Text>
          </Checkbox>
        </div>
      )}
      <Space>
        <Button
          type="primary"
          disabled={!modifie || (!!nouvelle && !nouvelle.nom.trim())}
          loading={enCours}
          onClick={enregistrer}
        >
          Enregistrer
        </Button>
        <Button
          disabled={!modifie}
          onClick={() => {
            setNom(lieux.noms?.[o.id] ?? '');
            setZone(lieux.affectations[o.id]);
            setNouvelle(null);
            setNonEss(nonEssAvant);
          }}
        >
          Annuler les modifications
        </Button>
      </Space>

      <Descriptions size="small" column={1} bordered>
        <Descriptions.Item label="Identifiant">
          <Typography.Text copyable>{o.id}</Typography.Text>
        </Descriptions.Item>
        <Descriptions.Item label="Genre">
          <AvecGenre g={o.genre}>{GENRES[o.genre]?.nom ?? o.genre}</AvecGenre>
          {o.genres.length > 1 && (
            <Typography.Text type="secondary"> ({o.genres.map((g) => GENRES[g]?.nom ?? g).join(', ')})</Typography.Text>
          )}
        </Descriptions.Item>
        <Descriptions.Item label="Source">{o.source}</Descriptions.Item>
        <Descriptions.Item label="Pilotage">
          <Pilotage o={o} />
        </Descriptions.Item>
        <Descriptions.Item label="Disponible">
          <Disponible o={o} />
        </Descriptions.Item>
      </Descriptions>

      <Typography.Title level={5} style={{ margin: 0 }}>
        Composants ({composants(o).length})
      </Typography.Title>
      <Table
        size="small"
        rowKey="cle"
        pagination={false}
        locale={{ emptyText: 'aucune valeur reçue' }}
        dataSource={composants(o).map((cle) => ({ cle, valeur: o.etat[cle] }))}
        columns={[
          {
            title: 'Composant',
            dataIndex: 'cle',
            width: 230,
            render: (c: string) => {
              const p = points?.points[c];
              return (
                <Space direction="vertical" size={0}>
                  <code>{c}</code>
                  {p && (
                    <Typography.Text type="secondary" className="hr-petit">
                      {libelle(p)}
                    </Typography.Text>
                  )}
                </Space>
              );
            },
          },
          {
            title: 'Valeur',
            dataIndex: 'valeur',
            render: (v: unknown, x: { cle: string }) => (
              <span className="hr-valeur-composant">
                {points?.points[x.cle] ? texteValeurPoint(points.points[x.cle], v) : texteValeur(v) || '—'}
              </span>
            ),
          },
          {
            title: 'Qualité',
            width: 100,
            render: (_: unknown, x: { cle: string }) => {
              const p = points?.points[x.cle];
              if (!points) return null;
              return p ? (
                <BadgeQualite p={p} v={points.valeurs[p.id]} />
              ) : (
                <Tooltip title="Hors registre : détail technique (point d'accès Matter, tableau, identité)">
                  <Typography.Text type="secondary">—</Typography.Text>
                </Tooltip>
              );
            },
          },
        ]}
      />

      <Typography.Title level={5} style={{ margin: 0 }}>
        Automatismes qui l’utilisent ({utilisent.length})
      </Typography.Title>
      {utilisent.length ? (
        <Space direction="vertical" size={4}>
          {utilisent.map(({ a, roles }) => (
            <Space key={a.id} size={6} wrap>
              <a href={lienAut(a)}>{a.nom}</a>
              <Tag color={COULEUR_ETAT[a.etat]}>{a.etat}</Tag>
              {a.prioritaire && <Tag color="volcano">prioritaire</Tag>}
              {a.genre === 'programme' && <Tag>Logic-Mesh</Tag>}
              <Typography.Text type="secondary" className="hr-petit">
                rôle {roles.map((r) => `« ${r} »`).join(', ')}
              </Typography.Text>
            </Space>
          ))}
        </Space>
      ) : (
        <Typography.Text type="secondary">aucun</Typography.Text>
      )}

      <Chronologie appareil={o.id} />

      <details>
        <summary className="hr-petit">État brut (tel que le lisent graphes et programmes)</summary>
        <BlocJson valeur={o.etat} hauteur={320} />
      </details>
    </Space>
  );
};

const ListeAppareils: React.FC<{ appareil?: string }> = ({ appareil }) => {
  const { objets, parId, lieux, recharger } = useCatalogue();
  const [recherche, setRecherche] = useState('');
  const [genres, setGenres] = useState<string[]>([]);
  const [lieu, setLieu] = useState<string | undefined>();
  const [auts, setAuts] = useState<FicheAut[]>([]);

  useEffect(() => {
    api
      .automatismes()
      .then((r) => setAuts(r.automatismes))
      .catch(() => {});
  }, []);

  const parAppareil = useMemo(() => {
    const n: Record<string, number> = {};
    for (const a of auts) for (const id of new Set(Object.values(a.objets ?? {}))) n[id] = (n[id] ?? 0) + 1;
    return n;
  }, [auts]);

  const lignes = useMemo(
    () =>
      objets
        .filter((o) => !genres.length || genres.includes(o.genre))
        .filter(
          (o) =>
            !lieu || (lieu === '__aucun' ? !o.etat.lieu : o.etat.lieu === lieu || o.etat.etage === lieu),
        )
        .filter((o) => `${o.nom} ${o.nom_source ?? ''} ${o.id}`.toLowerCase().includes(recherche.toLowerCase()))
        .sort((a, b) => a.genre.localeCompare(b.genre) || a.nom.localeCompare(b.nom, 'fr')),
    [objets, genres, lieu, recherche],
  );

  const sansLieu = objets.filter((o) => !o.etat.lieu).length;
  const presents = Array.from(new Set(objets.map((o) => o.genre)));
  const choisi = appareil ? parId[appareil] : undefined;

  return (
    <>
      <Typography.Paragraph type="secondary">
        Chaque appareil vient d’une passerelle (Matter, BLE) ou d’un sujet MQTT décrit dans la configuration
        (énergie, chauffe-eau, climatiseurs : lecture seule). Ses <b>composants</b> sont les valeurs qu’il publie ;
        son <b>nom</b> et son <b>lieu</b> se choisissent dans sa fiche (clic sur la ligne). Seuls les appareils{' '}
        <b>commandables</b> (lampes et prises autorisées dans la page Matter, départs du tableau, enceinte) reçoivent des
        commandes ; les appareils <b>protégés</b> ne sont jamais éteints par un automatisme.
      </Typography.Paragraph>
      {sansLieu > 0 && (
        <Alert
          type="info"
          showIcon
          className="hr-barre"
          message={`${sansLieu} appareil(s) sans lieu`}
          action={
            <Button size="small" onClick={() => setLieu('__aucun')}>
              Les afficher
            </Button>
          }
        />
      )}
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
          placeholder="Tous les genres"
          style={{ minWidth: 220 }}
          value={genres}
          onChange={setGenres}
          options={presents.map((g) => ({ value: g, label: <AvecGenre g={g}>{GENRES[g]?.nom ?? g}</AvecGenre> }))}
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
        <Typography.Text type="secondary">{lignes.length} appareil(s)</Typography.Text>
      </Space>
      <Table<Objet>
        size="small"
        rowKey="id"
        dataSource={lignes}
        pagination={false}
        rowClassName={(o) => (o.id === appareil ? 'hr-ligne-choisie hr-ligne-cliquable' : 'hr-ligne-cliquable')}
        onRow={(o) => ({ onClick: () => ouvrir(o.id) })}
        columns={[
          {
            title: 'Appareil',
            render: (_, o) => (
              <Space direction="vertical" size={0}>
                <AvecGenre g={o.genre}>{o.nom}</AvecGenre>
                <Typography.Text type="secondary" className="hr-petit">
                  {o.id}
                </Typography.Text>
              </Space>
            ),
          },
          {
            title: 'Lieu',
            width: 220,
            render: (_, o) =>
              o.etat.lieu ? texteLieu(lieux, o) : <Typography.Text type="secondary">aucun</Typography.Text>,
          },
          { title: 'État', render: (_, o) => resumeEtat(o) },
          { title: 'Composants', width: 110, align: 'right', render: (_, o) => composants(o).length },
          { title: 'Disponible', width: 110, render: (_, o) => <Disponible o={o} /> },
          { title: 'Pilotage', width: 170, render: (_, o) => <Pilotage o={o} /> },
          {
            title: 'Automatismes',
            width: 120,
            align: 'right',
            render: (_, o) => parAppareil[o.id] ?? <Typography.Text type="secondary">0</Typography.Text>,
          },
        ]}
      />
      <Drawer
        open={!!appareil}
        width={620}
        onClose={() => ouvrir()}
        title={choisi ? <AvecGenre g={choisi.genre}>{choisi.nom}</AvecGenre> : appareil}
        destroyOnClose
      >
        {choisi ? (
          <Fiche key={choisi.id} o={choisi} auts={auts} />
        ) : (
          <Typography.Text type="secondary">Appareil absent du catalogue.</Typography.Text>
        )}
      </Drawer>
    </>
  );
};

export type OngletAppareils = 'appareils' | 'lieux' | 'registre';

export const PageAppareils: React.FC<{ onglet: OngletAppareils; appareil?: string }> = ({ onglet, appareil }) => (
  <div className="hr-cadre">
    <Typography.Title level={4}>Appareils</Typography.Title>
    <Tabs
      activeKey={onglet}
      onChange={(k) => aller(k === 'appareils' ? '#/appareils' : `#/appareils/${k}`)}
      destroyInactiveTabPane
      items={[
        { key: 'appareils', label: 'Appareils', children: <ListeAppareils appareil={appareil} /> },
        { key: 'lieux', label: 'Lieux (étages et pièces)', children: <PageLieux /> },
        { key: 'registre', label: 'Registre des points', children: <PageRegistre /> },
      ]}
    />
  </div>
);
