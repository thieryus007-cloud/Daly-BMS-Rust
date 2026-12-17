import { DeleteOutlined, PlusOutlined, UndoOutlined } from '@ant-design/icons';
import {
  Alert,
  Button,
  Card,
  Col,
  Empty,
  Input,
  InputNumber,
  Popconfirm,
  Row,
  Select,
  Space,
  Tag,
  Tooltip,
  Typography,
} from 'antd';
import React, { useEffect, useMemo, useState } from 'react';

import { SelecteurLieu } from '../composants/SelecteurLieu';
import { useCatalogue } from '../contexte';
import { egaux, genre, idLibre, json, slug } from '../outils';
import type { Etage, Lieux, Objet, Zone } from '../types';
import { resumeEtat } from './Objets';

/** Les nouveaux lieux portent un identifiant provisoire, remplacé à l'enregistrement par un
 *  identifiant tiré du nom. Les identifiants existants ne changent jamais : les automatismes
 *  s'en servent (« zone » d'une commande). */
const PROVISOIRE = 'tmp-';
let compteur = 0;
const provisoire = () => `${PROVISOIRE}${++compteur}`;

function definitif(l: Lieux): Lieux {
  const pris = new Set<string>([...l.etages, ...l.zones].map((x) => x.id).filter((i) => !i.startsWith(PROVISOIRE)));
  const remplace: Record<string, string> = {};
  for (const x of [...l.etages, ...l.zones]) {
    if (x.id.startsWith(PROVISOIRE)) {
      const id = idLibre(slug(x.nom), pris);
      pris.add(id);
      remplace[x.id] = id;
    }
  }
  const r = (i?: string) => (i ? (remplace[i] ?? i) : i);
  return {
    etages: l.etages.map((e) => ({ ...e, id: r(e.id)! })),
    zones: l.zones.map((z) => ({ ...z, id: r(z.id)!, etage: r(z.etage) })),
    affectations: Object.fromEntries(Object.entries(l.affectations).map(([o, z]) => [o, r(z)!])),
  };
}

const SUGGESTIONS = ['Cuisine', 'Salle de bain', 'Chambre', 'Séjour', 'Couloir'];

const LigneZone: React.FC<{
  z: Zone;
  l: Lieux;
  maj: (z: Zone) => void;
  suppr: () => void;
  nbObjets: number;
  choixEtage?: boolean;
}> = ({ z, l, maj, suppr, nbObjets, choixEtage }) => (
  <div className="hr-lieu-ligne">
    <Input size="small" value={z.nom} onChange={(e) => maj({ ...z, nom: e.target.value })} style={{ width: 200 }} />
    {choixEtage && (
      <Select
        size="small"
        allowClear
        placeholder="sans étage"
        style={{ width: 150 }}
        value={z.etage}
        onChange={(v) => maj({ ...z, etage: v })}
        options={l.etages.map((e) => ({ value: e.id, label: e.nom }))}
      />
    )}
    <Typography.Text type="secondary" className="hr-petit">
      {z.id.startsWith(PROVISOIRE) ? 'nouveau' : z.id} · {nbObjets} objet(s)
    </Typography.Text>
    <Popconfirm
      title={`Supprimer « ${z.nom} » ?`}
      description={nbObjets ? `${nbObjets} objet(s) n’auront plus de lieu.` : undefined}
      onConfirm={suppr}
      okText="Supprimer"
      cancelText="Annuler"
    >
      <Button size="small" type="text" danger icon={<DeleteOutlined />} />
    </Popconfirm>
  </div>
);

const PuceObjet: React.FC<{ o: Objet | undefined; id: string; retirer?: () => void }> = ({ o, id, retirer }) => (
  <Tooltip title={o ? `${o.id} · ${resumeEtat(o) || 'pas de valeur'}` : 'absent du catalogue'}>
    <Tag closable={!!retirer} onClose={(e) => (e.preventDefault(), retirer?.())} className="hr-puce">
      {o ? `${genre(o.genre).icone} ${o.nom}` : id}
    </Tag>
  </Tooltip>
);

export const PageLieux: React.FC = () => {
  const { lieux, objets, parId, charge, enregistrerLieux } = useCatalogue();
  const [b, setB] = useState<Lieux>(lieux);
  const [enCours, setEnCours] = useState(false);

  useEffect(() => {
    setB(json(lieux));
  }, [lieux]);

  const modifie = charge && !egaux(b, lieux);
  const etages = useMemo(() => [...b.etages].sort((x, y) => y.niveau - x.niveau), [b.etages]);
  const objetsDe = (zone: string) =>
    Object.entries(b.affectations)
      .filter(([, z]) => z === zone)
      .map(([o]) => o)
      .sort((x, y) => (parId[x]?.nom ?? x).localeCompare(parId[y]?.nom ?? y, 'fr'));
  const sansLieu = objets.filter((o) => !b.affectations[o.id]).sort((x, y) => x.nom.localeCompare(y.nom, 'fr'));

  const majEtage = (e: Etage) => setB({ ...b, etages: b.etages.map((x) => (x.id === e.id ? e : x)) });
  const majZone = (z: Zone) => setB({ ...b, zones: b.zones.map((x) => (x.id === z.id ? z : x)) });
  const supprZone = (id: string) =>
    setB({
      ...b,
      zones: b.zones.filter((x) => x.id !== id),
      affectations: Object.fromEntries(Object.entries(b.affectations).filter(([, z]) => z !== id)),
    });
  const supprEtage = (id: string) =>
    setB({
      ...b,
      etages: b.etages.filter((x) => x.id !== id),
      zones: b.zones.map((z) => (z.etage === id ? { ...z, etage: undefined } : z)),
    });
  const ajouterZone = (nom: string, genreZone: 'piece' | 'exterieur', etage?: string) =>
    setB({ ...b, zones: [...b.zones, { id: provisoire(), nom, genre: genreZone, etage }] });
  const ajouterEtage = () => {
    const niveau = b.etages.length ? Math.max(...b.etages.map((e) => e.niveau)) + 1 : 0;
    setB({ ...b, etages: [...b.etages, { id: provisoire(), nom: `Étage ${niveau}`, niveau }] });
  };
  const affecter = (objet: string, zone?: string) => {
    const a = { ...b.affectations };
    if (zone) a[objet] = zone;
    else delete a[objet];
    setB({ ...b, affectations: a });
  };

  const enregistrer = async () => {
    const vides = [...b.etages, ...b.zones].filter((x) => !x.nom.trim());
    if (vides.length) return;
    setEnCours(true);
    await enregistrerLieux(definitif(json(b)));
    setEnCours(false);
  };

  const sansEtage = b.zones.filter((z) => !z.etage && z.genre === 'piece');
  const exterieurs = b.zones.filter((z) => z.genre === 'exterieur');
  const nomsVides = [...b.etages, ...b.zones].some((x) => !x.nom.trim());

  const blocZone = (z: Zone) => {
    const liste = objetsDe(z.id);
    return (
      <div key={z.id} className="hr-lieu-zone">
        <Typography.Text strong>
          {z.genre === 'exterieur' ? '🌳 ' : ''}
          {z.nom || '(sans nom)'}
        </Typography.Text>
        <div>
          {liste.length ? (
            liste.map((o) => <PuceObjet key={o} id={o} o={parId[o]} retirer={() => affecter(o)} />)
          ) : (
            <Typography.Text type="secondary" className="hr-petit">
              aucun objet
            </Typography.Text>
          )}
        </div>
      </div>
    );
  };

  return (
    <div className="hr-cadre">
      <Space className="hr-titre-ligne" wrap>
        <Typography.Title level={4} style={{ margin: 0 }}>
          Lieux
        </Typography.Title>
        <Button type="primary" disabled={!modifie || nomsVides} loading={enCours} onClick={enregistrer}>
          Enregistrer
        </Button>
        <Button icon={<UndoOutlined />} disabled={!modifie} onClick={() => setB(json(lieux))}>
          Annuler les modifications
        </Button>
        {modifie && <Tag color="orange">modifications non enregistrées</Tag>}
      </Space>
      <Typography.Paragraph type="secondary">
        Étages, pièces et espaces extérieurs, sur le modèle de Home Assistant. Chaque objet se range dans une pièce
        ou un extérieur ; une commande d’automatisme peut viser une pièce ou un étage entier (par exemple « éteindre
        toutes les lampes de la pièce »). L’identifiant d’un lieu est tiré de son nom au premier enregistrement, puis
        ne change plus.
      </Typography.Paragraph>
      {nomsVides && <Alert type="warning" showIcon message="Chaque étage et chaque lieu doit avoir un nom." className="hr-barre" />}
      <Row gutter={16}>
        <Col xs={24} xl={11}>
          <Card
            size="small"
            title="Étages et pièces"
            extra={
              <Button size="small" icon={<PlusOutlined />} onClick={ajouterEtage}>
                Étage
              </Button>
            }
            className="hr-carte"
          >
            {etages.length === 0 && <Empty description="Aucun étage" image={Empty.PRESENTED_IMAGE_SIMPLE} />}
            {etages.map((e) => {
              const pieces = b.zones.filter((z) => z.etage === e.id && z.genre === 'piece');
              return (
                <div key={e.id} className="hr-etage">
                  <div className="hr-lieu-ligne">
                    <Input value={e.nom} onChange={(x) => majEtage({ ...e, nom: x.target.value })} style={{ width: 200 }} />
                    <Tooltip title="Niveau : 0 = rez-de-chaussée, négatif = sous-sol (ordre d’affichage)">
                      <InputNumber value={e.niveau} onChange={(v) => majEtage({ ...e, niveau: Number(v ?? 0) })} style={{ width: 70 }} />
                    </Tooltip>
                    <Typography.Text type="secondary" className="hr-petit">
                      {e.id.startsWith(PROVISOIRE) ? 'nouveau' : e.id}
                    </Typography.Text>
                    <Popconfirm
                      title={`Supprimer l’étage « ${e.nom} » ?`}
                      description={pieces.length ? `Ses ${pieces.length} pièce(s) restent, sans étage.` : undefined}
                      onConfirm={() => supprEtage(e.id)}
                      okText="Supprimer"
                      cancelText="Annuler"
                    >
                      <Button size="small" type="text" danger icon={<DeleteOutlined />} />
                    </Popconfirm>
                  </div>
                  <div className="hr-etage__pieces">
                    {pieces.map((z) => (
                      <LigneZone key={z.id} z={z} l={b} maj={majZone} suppr={() => supprZone(z.id)} nbObjets={objetsDe(z.id).length} />
                    ))}
                    <Space size={4} wrap>
                      <Typography.Text type="secondary" className="hr-petit">
                        Ajouter :
                      </Typography.Text>
                      {SUGGESTIONS.map((s) => (
                        <Button key={s} size="small" onClick={() => ajouterZone(s, 'piece', e.id)}>
                          {s}
                        </Button>
                      ))}
                      <Button size="small" icon={<PlusOutlined />} onClick={() => ajouterZone('Nouvelle pièce', 'piece', e.id)}>
                        Autre
                      </Button>
                    </Space>
                  </div>
                </div>
              );
            })}
          </Card>
          <Card
            size="small"
            title="Pièces sans étage"
            extra={
              <Button size="small" icon={<PlusOutlined />} onClick={() => ajouterZone('Nouvelle pièce', 'piece')}>
                Pièce
              </Button>
            }
            className="hr-carte"
          >
            {sansEtage.length === 0 && (
              <Typography.Text type="secondary" className="hr-petit">
                Aucune (une cantina peut aussi être un étage de niveau −1).
              </Typography.Text>
            )}
            {sansEtage.map((z) => (
              <LigneZone key={z.id} z={z} l={b} maj={majZone} suppr={() => supprZone(z.id)} nbObjets={objetsDe(z.id).length} choixEtage />
            ))}
          </Card>
          <Card
            size="small"
            title="Espaces extérieurs"
            extra={
              <Button size="small" icon={<PlusOutlined />} onClick={() => ajouterZone('Nouvel espace', 'exterieur')}>
                Extérieur
              </Button>
            }
            className="hr-carte"
          >
            {exterieurs.length === 0 && (
              <Typography.Text type="secondary" className="hr-petit">
                Aucun.
              </Typography.Text>
            )}
            {exterieurs.map((z) => (
              <LigneZone key={z.id} z={z} l={b} maj={majZone} suppr={() => supprZone(z.id)} nbObjets={objetsDe(z.id).length} choixEtage />
            ))}
          </Card>
        </Col>
        <Col xs={24} xl={13}>
          <Card size="small" title="Objets par étage et par pièce" className="hr-carte">
            {etages.map((e) => {
              const zones = b.zones.filter((z) => z.etage === e.id);
              const n = zones.reduce((s, z) => s + objetsDe(z.id).length, 0);
              return (
                <div key={e.id} className="hr-vue-etage">
                  <Typography.Title level={5}>
                    ▤ {e.nom} <Typography.Text type="secondary">({n} objet(s))</Typography.Text>
                  </Typography.Title>
                  {zones.length ? zones.map(blocZone) : <Typography.Text type="secondary">aucune pièce</Typography.Text>}
                </div>
              );
            })}
            {sansEtage.length > 0 && (
              <div className="hr-vue-etage">
                <Typography.Title level={5}>Sans étage</Typography.Title>
                {sansEtage.map(blocZone)}
              </div>
            )}
            {exterieurs.length > 0 && (
              <div className="hr-vue-etage">
                <Typography.Title level={5}>Extérieurs</Typography.Title>
                {exterieurs.map(blocZone)}
              </div>
            )}
            <div className="hr-vue-etage">
              <Typography.Title level={5}>
                Objets sans lieu <Typography.Text type="secondary">({sansLieu.length})</Typography.Text>
              </Typography.Title>
              {sansLieu.map((o) => (
                <div key={o.id} className="hr-lieu-ligne">
                  <span className="hr-sans-lieu__nom">
                    {genre(o.genre).icone} {o.nom}
                  </span>
                  <Typography.Text type="secondary" className="hr-petit">
                    {o.id}
                  </Typography.Text>
                  <SelecteurLieu lieux={b} size="small" onChange={(z) => affecter(o.id, z)} placeholder="Ranger dans…" />
                </div>
              ))}
            </div>
          </Card>
        </Col>
      </Row>
    </div>
  );
};
