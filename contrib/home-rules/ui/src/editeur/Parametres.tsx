import { DeleteOutlined, PlusOutlined } from '@ant-design/icons';
import {
  AutoComplete,
  Button,
  Card,
  Checkbox,
  Dropdown,
  Empty,
  Form,
  Input,
  InputNumber,
  Popconfirm,
  Radio,
  Select,
  Space,
  Tag,
  Typography,
} from 'antd';
import React, { useState } from 'react';

import { SelecteurObjet } from '../composants/SelecteurObjet';
import { useCatalogue } from '../contexte';
import { EVENEMENTS_MATTER, genre, GESTES, JOURS, resumeDeclencheur, texteValeur, valeurSaisie } from '../outils';
import type { Declencheur, Meta } from '../types';
import { ROLE_VALIDE, roleLibre } from './Graphe';

const TYPES: { value: Declencheur['type']; label: string; aide: string }[] = [
  { value: 'evenement', label: 'Appui de bouton', aide: 'Un geste terminé sur un bouton ou une molette' },
  { value: 'etat', label: 'Changement d’état', aide: 'Une valeur change, ou une condition devient vraie (éventuellement tenue un certain temps)' },
  { value: 'heure', label: 'Heure fixe', aide: 'Chaque jour ou certains jours, à HH:MM (heure de Paris)' },
  { value: 'soleil', label: 'Soleil', aide: 'Lever ou coucher du soleil, avec décalage (exige [lieu] dans config.toml)' },
  { value: 'intervalle', label: 'Intervalle', aide: 'Toutes les N secondes' },
];

function nouveau(type: Declencheur['type'], role: string): Declencheur {
  switch (type) {
    case 'evenement':
      return { type, objet: role };
    case 'etat':
      return { type, objet: role };
    case 'heure':
      return { type, a: '07:00' };
    case 'soleil':
      return { type, evenement: 'coucher' };
    case 'intervalle':
      return { type, secondes: 300 };
  }
}

/** Retire les champs vides (le service les traite comme absents). */
function propre<T extends object>(d: T): T {
  return Object.fromEntries(
    Object.entries(d).filter(([, v]) => v !== undefined && v !== null && v !== '' && !(Array.isArray(v) && v.length === 0)),
  ) as T;
}

const Champ: React.FC<{ label: string; children: React.ReactNode; aide?: string }> = ({ label, children, aide }) => (
  <Form.Item label={label} tooltip={aide} style={{ marginBottom: 8 }}>
    {children}
  </Form.Item>
);

const EditeurDeclencheur: React.FC<{ d: Declencheur; meta: Meta; maj: (d: Declencheur) => void }> = ({ d, meta, maj }) => {
  const { parId } = useCatalogue();
  const roles = Object.keys(meta.objets ?? {});
  const optionsRoles = roles.map((r) => {
    const o = parId[meta.objets![r]];
    return { value: r, label: `${r} → ${o ? `${genre(o.genre).icone} ${o.nom}` : meta.objets![r]}` };
  });
  const m = (patch: Record<string, unknown>) => maj(propre({ ...d, ...patch }) as Declencheur);

  switch (d.type) {
    case 'evenement': {
      const o = parId[meta.objets?.[d.objet] ?? ''];
      return (
        <>
          <Champ label="Bouton (rôle)">
            <Select value={d.objet} options={optionsRoles} onChange={(v) => m({ objet: v })} style={{ width: 280 }} />
          </Champ>
          {o?.molette && (
            <Champ label="Canal de la molette">
              <Select
                allowClear
                placeholder="tous"
                value={d.canal}
                onChange={(v) => m({ canal: v })}
                style={{ width: 120 }}
                options={[1, 2, 3].map((c) => ({ value: c, label: `canal ${c}` }))}
              />
            </Champ>
          )}
          <Champ label="Touche (endpoint)" aide="Numéro de touche Matter ; vide = toutes. Le bouton double BILRESA : 1 et 2.">
            <InputNumber min={1} value={d.bouton} onChange={(v) => m({ bouton: v ?? undefined })} placeholder="toutes" />
          </Champ>
          <Champ label="Geste">
            <Select
              allowClear
              placeholder="tous"
              value={d.geste}
              onChange={(v) => m({ geste: v })}
              style={{ width: 220 }}
              options={GESTES.map((g) => ({ value: g, label: g }))}
            />
          </Champ>
          <Champ
            label="Événements Matter"
            aide="Par défaut, seuls les gestes terminés déclenchent : multi_press_complete, long_press, switch_latched."
          >
            <Select
              mode="multiple"
              allowClear
              placeholder="par défaut : gestes terminés"
              value={d.evenements ?? []}
              onChange={(v) => m({ evenements: v })}
              style={{ minWidth: 320 }}
              options={EVENEMENTS_MATTER.map((e) => ({ value: e, label: e }))}
            />
          </Champ>
        </>
      );
    }
    case 'etat': {
      const o = parId[meta.objets?.[d.objet] ?? ''];
      const cles = o ? Object.keys(o.etat).sort() : [];
      return (
        <>
          <Champ label="Objet (rôle)">
            <Select value={d.objet} options={optionsRoles} onChange={(v) => m({ objet: v })} style={{ width: 280 }} />
          </Champ>
          <Champ label="Clé" aide="Valeur suivie (on, power_w, occupied…). Vide : tout changement de l’objet.">
            <AutoComplete
              allowClear
              value={d.cle}
              onChange={(v) => m({ cle: v || undefined })}
              options={cles.map((c) => ({ value: c, label: `${c} (${texteValeur(o!.etat[c])})` }))}
              style={{ width: 280 }}
              placeholder="power_w"
              filterOption={(s, x) => String(x?.value).includes(s)}
            />
          </Champ>
          <Champ label="Égale à" aide="Nombre, true/false ou texte">
            <Input value={texteValeur(d.egal)} onChange={(e) => m({ egal: valeurSaisie(e.target.value) })} style={{ width: 180 }} />
          </Champ>
          <Champ label="Au-dessus de">
            <InputNumber value={d.au_dessus} onChange={(v) => m({ au_dessus: v ?? undefined })} />
          </Champ>
          <Champ label="En dessous de">
            <InputNumber value={d.en_dessous} onChange={(v) => m({ en_dessous: v ?? undefined })} />
          </Champ>
          <Champ label="Tenue pendant" aide="La condition doit rester vraie ce nombre de secondes (« pas de présence depuis 10 min »).">
            <InputNumber min={0} value={d.pendant_s} onChange={(v) => m({ pendant_s: v || undefined })} addonAfter="s" />
          </Champ>
          <Typography.Text type="secondary" className="hr-petit">
            Avec une condition, le déclenchement a lieu quand elle passe de fausse à vraie ; sans condition, à chaque
            changement de la clé.
          </Typography.Text>
        </>
      );
    }
    case 'heure':
      return (
        <>
          <Champ label="Heure">
            <Input type="time" value={d.a} onChange={(e) => m({ a: e.target.value })} style={{ width: 130 }} />
          </Champ>
          <Champ label="Jours" aide="Aucun coché : tous les jours">
            <Checkbox.Group
              value={d.jours ?? []}
              onChange={(v) => m({ jours: (v as number[]).sort() })}
              options={JOURS.map((j, i) => ({ value: i + 1, label: j }))}
            />
          </Champ>
        </>
      );
    case 'soleil':
      return (
        <>
          <Champ label="Moment">
            <Radio.Group value={d.evenement} onChange={(e) => m({ evenement: e.target.value })}>
              <Radio.Button value="lever">lever</Radio.Button>
              <Radio.Button value="coucher">coucher</Radio.Button>
            </Radio.Group>
          </Champ>
          <Champ label="Décalage" aide="En minutes, négatif = avant">
            <InputNumber value={d.decalage_min} onChange={(v) => m({ decalage_min: v || undefined })} addonAfter="min" />
          </Champ>
        </>
      );
    case 'intervalle':
      return (
        <Champ label="Toutes les">
          <InputNumber min={1} value={d.secondes} onChange={(v) => m({ secondes: v ?? 1 })} addonAfter="s" />
        </Champ>
      );
  }
};

type Props = {
  meta: Meta;
  maj: (m: Meta) => void;
  renommerRole: (ancien: string, nouveau: string) => void;
  usages: (role: string) => number;
};

export const Parametres: React.FC<Props> = ({ meta, maj, renommerRole, usages }) => {
  const { parId } = useCatalogue();
  const roles = meta.objets ?? {};
  const decl = meta.declencheurs ?? [];
  const [nouveauRole, setNouveauRole] = useState('');
  const [nouvelObjet, setNouvelObjet] = useState<string | undefined>();
  const [edition, setEdition] = useState<Record<string, string>>({});

  const majDecl = (i: number, d: Declencheur) => maj({ ...meta, declencheurs: decl.map((x, j) => (j === i ? d : x)) });
  const roleDefaut = Object.keys(roles)[0] ?? '';

  const ajouterRole = () => {
    if (!nouvelObjet) return;
    const o = parId[nouvelObjet];
    const r = nouveauRole.trim() || roleLibre(o?.genre ?? 'objet', Object.keys(roles));
    if (!ROLE_VALIDE.test(r) || roles[r]) return;
    maj({ ...meta, objets: { ...roles, [r]: nouvelObjet } });
    setNouveauRole('');
    setNouvelObjet(undefined);
  };

  const roleSaisi = nouveauRole.trim();
  const roleInvalide = roleSaisi !== '' && (!ROLE_VALIDE.test(roleSaisi) || !!roles[roleSaisi]);

  return (
    <div className="hr-onglet">
      <Card size="small" title="Général" className="hr-carte">
        <Form layout="vertical">
          <Form.Item label="Nom" required>
            <Input value={meta.nom} onChange={(e) => maj({ ...meta, nom: e.target.value })} style={{ maxWidth: 520 }} />
          </Form.Item>
          <Form.Item label="Description">
            <Input.TextArea
              autoSize={{ minRows: 2, maxRows: 6 }}
              value={meta.description ?? ''}
              onChange={(e) => maj({ ...meta, description: e.target.value || undefined })}
              style={{ maxWidth: 720 }}
            />
          </Form.Item>
          <Form.Item>
            <Checkbox
              checked={!!meta.prioritaire}
              onChange={(e) => maj({ ...meta, prioritaire: e.target.checked || undefined })}
            >
              Règle prioritaire (énergie) : confirmation avant tout changement d’état ou enregistrement, alerte
              Telegram si elle tombe en erreur, est suspendue ou ne publie plus sa décision
            </Checkbox>
          </Form.Item>
          <Form.Item label="Si un déclencheur arrive alors qu’une minuterie de l’automatisme est en attente">
            <Radio.Group value={meta.execution ?? 'file'} onChange={(e) => maj({ ...meta, execution: e.target.value })}>
              <Space direction="vertical">
                <Radio value="file">tout traiter (file)</Radio>
                <Radio value="unique">l’ignorer tant que la minuterie attend (unique)</Radio>
                <Radio value="redemarrer">annuler les minuteries en attente puis le traiter (redémarrer)</Radio>
              </Space>
            </Radio.Group>
          </Form.Item>
        </Form>
      </Card>

      <Card size="small" title="Rôles (objets utilisés par le graphe)" className="hr-carte">
        <Typography.Paragraph type="secondary" className="hr-petit">
          Le graphe lit <code>objets.&lt;rôle&gt;</code> et commande un rôle. Renommer un rôle met à jour les
          déclencheurs, les nœuds « Maison », les expressions (<code>objets.ancien</code>) et les tests.
        </Typography.Paragraph>
        {Object.keys(roles).length === 0 && <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description="Aucun rôle" />}
        {Object.entries(roles).map(([r, id]) => {
          const saisie = edition[r] ?? r;
          const invalide = saisie !== r && (!ROLE_VALIDE.test(saisie) || !!roles[saisie]);
          const n = usages(r);
          return (
            <div key={r} className="hr-role">
              <Input
                value={saisie}
                status={invalide ? 'error' : undefined}
                style={{ width: 170 }}
                onChange={(e) => setEdition({ ...edition, [r]: e.target.value })}
                onBlur={() => {
                  if (saisie !== r && !invalide) renommerRole(r, saisie);
                  setEdition(({ [r]: _, ...reste }) => reste);
                }}
                onPressEnter={(e) => (e.target as HTMLInputElement).blur()}
              />
              <span>→</span>
              <SelecteurObjet value={id} allowClear={false} onChange={(v) => v && maj({ ...meta, objets: { ...roles, [r]: v } })} style={{ width: 320 }} />
              <Tag>{n} usage(s)</Tag>
              <Popconfirm
                title={`Retirer le rôle « ${r} » ?`}
                description={n ? `Il est encore utilisé ${n} fois : le graphe ou les déclencheurs devront être corrigés.` : undefined}
                onConfirm={() => {
                  const { [r]: _, ...reste } = roles;
                  maj({ ...meta, objets: reste });
                }}
                okText="Retirer"
                cancelText="Annuler"
              >
                <Button type="text" danger icon={<DeleteOutlined />} />
              </Popconfirm>
            </div>
          );
        })}
        <div className="hr-role">
          <Input
            placeholder="rôle (auto)"
            value={nouveauRole}
            status={roleInvalide ? 'error' : undefined}
            onChange={(e) => setNouveauRole(e.target.value)}
            style={{ width: 170 }}
          />
          <span>→</span>
          <SelecteurObjet value={nouvelObjet} onChange={setNouvelObjet} style={{ width: 320 }} />
          <Button icon={<PlusOutlined />} disabled={!nouvelObjet || roleInvalide} onClick={ajouterRole}>
            Ajouter
          </Button>
        </div>
        {roleInvalide && (
          <Typography.Text type="danger" className="hr-petit">
            Rôle : lettres minuscules, chiffres et _, sans tiret ni accent, et pas déjà pris.
          </Typography.Text>
        )}
      </Card>

      <Card
        size="small"
        title="Déclencheurs"
        className="hr-carte"
        extra={
          <Dropdown
            menu={{
              items: TYPES.map((t) => ({ key: t.value, label: `${t.label} — ${t.aide}` })),
              onClick: (e) => maj({ ...meta, declencheurs: [...decl, nouveau(e.key as Declencheur['type'], roleDefaut)] }),
            }}
          >
            <Button size="small" icon={<PlusOutlined />}>
              Déclencheur
            </Button>
          </Dropdown>
        }
      >
        {decl.length === 0 && (
          <Empty image={Empty.PRESENTED_IMAGE_SIMPLE} description="Aucun déclencheur : l’automatisme ne tourne jamais (sauf simulation)." />
        )}
        {decl.map((d, i) => (
          <Card
            key={i}
            size="small"
            type="inner"
            className="hr-declencheur"
            title={
              <Space>
                <Select
                  size="small"
                  value={d.type}
                  style={{ width: 180 }}
                  options={TYPES.map((t) => ({ value: t.value, label: t.label }))}
                  onChange={(t) => majDecl(i, nouveau(t, 'objet' in d ? d.objet : roleDefaut))}
                />
                <Typography.Text type="secondary">{resumeDeclencheur(d)}</Typography.Text>
              </Space>
            }
            extra={
              <Button
                size="small"
                type="text"
                danger
                icon={<DeleteOutlined />}
                onClick={() => maj({ ...meta, declencheurs: decl.filter((_, j) => j !== i) })}
              />
            }
          >
            <Form layout="inline" className="hr-form-decl">
              <EditeurDeclencheur d={d} meta={meta} maj={(x) => majDecl(i, x)} />
            </Form>
          </Card>
        ))}
      </Card>
    </div>
  );
};
