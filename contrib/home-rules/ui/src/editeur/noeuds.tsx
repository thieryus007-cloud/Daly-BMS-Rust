// Nœuds personnalisés de la palette (« Maison »), un par `kind` connu du service
// (src/moteur.rs) : ils écrivent `content.config` du nœud. Les champs texte acceptent un
// gabarit `{{ expression }}` évalué sur l'entrée du nœud ; un nombre saisi est enregistré
// comme nombre (le moteur ne lit les gabarits que dans le texte).

import { BellOutlined, ClockCircleOutlined, DownOutlined, EyeOutlined, NumberOutlined, ThunderboltOutlined } from '@ant-design/icons';
import {
  CodeEditor,
  createJdmNode,
  GraphNode,
  type MinimalNodeProps,
  type MinimalNodeSpecification,
  useDecisionGraphActions,
  useDecisionGraphState,
} from '@gorules/jdm-editor';
import { AutoComplete, Button, Checkbox, Input, InputNumber, Radio, Select, Space, Typography } from 'antd';
import React, { useCallback, useMemo, useState } from 'react';

import { SelecteurLieu } from '../composants/SelecteurLieu';
import { nomLieu, useCatalogue, useRoles } from '../contexte';
import { ACTIONS, actionsPour, genre, NOMS_ACTIONS, texteValeur, valeurSaisie } from '../outils';
import type { Objet } from '../types';

type PropsNoeud = MinimalNodeProps & { specification: MinimalNodeSpecification };
type Config = Record<string, any>;
const VIDE: Config = {};

function useConfig(id: string) {
  const { updateNode } = useDecisionGraphActions();
  const noeud = useDecisionGraphState((s) => (s.decisionGraph?.nodes ?? []).find((n) => n.id === id));
  const disabled = useDecisionGraphState((s) => !!s.disabled);
  const config: Config = noeud?.content?.config ?? VIDE;
  const maj = useCallback(
    (patch: Config) =>
      updateNode(id, (draft) => {
        const c: Config = { ...(draft.content?.config ?? {}), ...patch };
        for (const k of Object.keys(c)) if (c[k] === undefined || c[k] === null || c[k] === '') delete c[k];
        draft.content = { ...(draft.content ?? {}), config: c };
        return draft;
      }),
    [id, updateNode],
  );
  return { config, maj, disabled };
}

/** Objet désigné par un champ `objet` : rôle de l'automatisme ou identifiant (`matter:2`). */
function useCible(valeur: unknown): { id?: string; objet?: Objet; role?: string } {
  const roles = useRoles();
  const { parId } = useCatalogue();
  if (typeof valeur !== 'string' || !valeur) return {};
  const id = roles[valeur] ?? (valeur.includes(':') ? valeur : undefined);
  return { id, objet: id ? parId[id] : undefined, role: roles[valeur] ? valeur : undefined };
}

/** Champ « objet » : un rôle de l'automatisme, ou un objet du catalogue, ou un gabarit. */
const ChampObjet: React.FC<{
  value?: string;
  onChange: (v?: string) => void;
  commandables?: boolean;
  disabled?: boolean;
}> = ({ value, onChange, commandables, disabled }) => {
  const roles = useRoles();
  const { objets, parId } = useCatalogue();
  const options = useMemo(
    () => [
      {
        label: 'Rôles de l’automatisme',
        options: Object.entries(roles).map(([r, id]) => ({
          value: r,
          label: (
            <span>
              <b>{r}</b> → {parId[id] ? `${genre(parId[id].genre).icone} ${parId[id].nom}` : id}
            </span>
          ),
        })),
      },
      {
        label: commandables ? 'Objets commandables' : 'Objets',
        options: objets
          .filter((o) => !commandables || o.commandable)
          .sort((a, b) => a.nom.localeCompare(b.nom, 'fr'))
          .map((o) => ({
            value: o.id,
            label: (
              <span>
                {genre(o.genre).icone} {o.nom} <Typography.Text type="secondary">{o.id}</Typography.Text>
              </span>
            ),
          })),
      },
    ],
    [roles, objets, parId, commandables],
  );
  return (
    <AutoComplete
      size="small"
      value={value}
      onChange={(v) => onChange(v || undefined)}
      options={options}
      disabled={disabled}
      placeholder="rôle (lampe) ou objet (matter:2)"
      style={{ width: '100%' }}
      popupMatchSelectWidth={320}
      filterOption={(s, o) => String((o as { value?: string })?.value ?? '').toLowerCase().includes(s.toLowerCase())}
    />
  );
};

const ChampTexte: React.FC<{
  value: unknown;
  onChange: (v: unknown) => void;
  placeholder?: string;
  disabled?: boolean;
}> = ({ value, onChange, placeholder, disabled }) => (
  <CodeEditor
    type="template"
    value={texteValeur(value)}
    onChange={(t) => onChange(valeurSaisie(t))}
    placeholder={placeholder}
    disabled={disabled}
    maxRows={4}
  />
);

const Etiquette: React.FC<{ children: React.ReactNode }> = ({ children }) => (
  <Typography.Text type="secondary" className="hr-noeud__etiquette">
    {children}
  </Typography.Text>
);

/** Enveloppe commune : nœud GoRules, résumé, formulaire repliable. */
const Coquille: React.FC<
  PropsNoeud & { resume: React.ReactNode; alerte?: React.ReactNode; ouvertDefaut: boolean; children: React.ReactNode }
> = ({ id, data, selected, specification, resume, alerte, ouvertDefaut, children }) => {
  const [ouvert, setOuvert] = useState(ouvertDefaut);
  return (
    <GraphNode
      id={id}
      specification={specification}
      name={data?.name}
      isSelected={selected}
      noBodyPadding
      handleLeft
      handleRight
      actions={[
        <Button
          key="ouvrir"
          type="text"
          size="small"
          style={{ marginLeft: 'auto', transform: ouvert ? 'rotate(180deg)' : undefined }}
          onClick={() => setOuvert((o) => !o)}
          icon={<DownOutlined />}
        />,
      ]}
    >
      <div className="hr-noeud">
        <div className="hr-noeud__resume">{resume}</div>
        {alerte && <div className="hr-noeud__alerte">{alerte}</div>}
        {ouvert && <div className="hr-noeud__form nodrag nowheel">{children}</div>}
      </div>
    </GraphNode>
  );
};

// ── Appareil : commande ───────────────────────────────────────────────────────────────

const NoeudCommande: React.FC<PropsNoeud> = (p) => {
  const { config, maj, disabled } = useConfig(p.id);
  const { lieux } = useCatalogue();
  const [modeZone, setModeZone] = useState(config.zone !== undefined && config.objet === undefined);
  const cible = useCible(config.objet);
  const actions = modeZone ? actionsPour({ genre: config.genre ?? 'lampe', genres: [] }) : cible.objet ? actionsPour(cible.objet) : ACTIONS;
  const action: string | undefined = config.action;
  const nomCible = modeZone
    ? `${config.zone ? nomLieu(lieux, config.zone) : '?'}${config.genre ? ` (${config.genre}s)` : ''}`
    : cible.objet
      ? `${genre(cible.objet.genre).icone} ${cible.objet.nom}`
      : (config.objet ?? '?');
  const valeur =
    action === 'color' && config.valeur && typeof config.valeur === 'object'
      ? `teinte ${config.valeur.teinte ?? '?'}, saturation ${config.valeur.saturation ?? '?'}`
      : texteValeur(config.valeur);
  let alerte: React.ReactNode = null;
  if (!modeZone && cible.objet && !cible.objet.commandable) alerte = 'objet en lecture seule : commande refusée';
  else if (!modeZone && cible.objet?.protege && (action === 'off' || action === 'toggle'))
    alerte = 'objet protégé : off et toggle refusés';
  else if (!modeZone && config.objet && !cible.id && !String(config.objet).includes('{{')) alerte = `rôle « ${config.objet} » non défini`;
  else if (action && !action.includes('{{') && !actions.includes(action)) alerte = `action « ${action} » impossible sur cet objet`;

  return (
    <Coquille
      {...p}
      ouvertDefaut={!action}
      alerte={alerte}
      resume={
        <span>
          {modeZone ? '▤ ' : ''}
          <b>{nomCible}</b> · {action ? (NOMS_ACTIONS[action] ?? action) : 'action ?'}
          {valeur && action !== 'on' && action !== 'off' && action !== 'toggle' ? ` ${valeur}` : ''}
          {config.forcer ? ' · forcé' : ''}
        </span>
      }
    >
      <Radio.Group
        size="small"
        value={modeZone ? 'zone' : 'objet'}
        disabled={disabled}
        onChange={(e) => {
          const z = e.target.value === 'zone';
          setModeZone(z);
          maj(z ? { objet: undefined } : { zone: undefined, genre: undefined });
        }}
      >
        <Radio.Button value="objet">un objet</Radio.Button>
        <Radio.Button value="zone">une pièce ou un étage</Radio.Button>
      </Radio.Group>
      {modeZone ? (
        <>
          <Etiquette>Pièce ou étage</Etiquette>
          <SelecteurLieu lieux={lieux} etages size="small" value={config.zone} onChange={(v) => maj({ zone: v })} style={{ width: '100%' }} disabled={disabled} />
          <Etiquette>Objets visés</Etiquette>
          <Select
            size="small"
            allowClear
            placeholder="tous les objets commandables"
            value={config.genre}
            onChange={(v) => maj({ genre: v })}
            disabled={disabled}
            style={{ width: '100%' }}
            options={[
              { value: 'lampe', label: '💡 lampes' },
              { value: 'prise', label: '🔌 prises' },
              { value: 'enceinte', label: '🎵 enceintes' },
            ]}
          />
        </>
      ) : (
        <>
          <Etiquette>Objet</Etiquette>
          <ChampObjet value={config.objet} onChange={(v) => maj({ objet: v })} commandables disabled={disabled} />
        </>
      )}
      <Etiquette>Action</Etiquette>
      <Select
        size="small"
        value={action}
        onChange={(v) => maj({ action: v, valeur: ['brightness', 'color_temp', 'color', 'jouer', 'volume', 'arreter', 'annoncer'].includes(v) ? config.valeur : undefined })}
        disabled={disabled}
        style={{ width: '100%' }}
        placeholder="choisir"
        options={actions.map((a) => ({ value: a, label: `${NOMS_ACTIONS[a] ?? a} (${a})` }))}
      />
      {(action === 'brightness' || action === 'color_temp') && (
        <>
          <Etiquette>{action === 'brightness' ? 'Luminosité en % (1 à 100)' : 'Température en kelvins'}</Etiquette>
          <ChampTexte
            value={config.valeur}
            onChange={(v) => maj({ valeur: v })}
            disabled={disabled}
            placeholder={action === 'brightness' ? '{{ niveau }} ou 50' : '2700'}
          />
        </>
      )}
      {action && ['jouer', 'volume', 'arreter', 'annoncer'].includes(action) && (
        <>
          <Etiquette>
            {action === 'jouer'
              ? 'Liste (mix, favoris, heure, redecouvrir, jamais, ou son nom), ou ordre complet'
              : action === 'volume'
                ? 'Volume, ou volume et durée'
                : action === 'annoncer'
                  ? 'Phrase à dire (300 caractères au plus), ou phrase et volume'
                  : 'Durée de la baisse en minutes (vide : tout de suite)'}
          </Etiquette>
          <ChampTexte
            value={config.valeur}
            onChange={(v) => maj({ valeur: v })}
            disabled={disabled}
            placeholder={
              action === 'jouer'
                ? 'mix ou {{ {liste: "mix", volume: 8, duree_min: 10} }}'
                : action === 'volume'
                  ? '8 ou {{ {volume: 8, duree_min: 5} }}'
                  : action === 'annoncer'
                    ? 'Le repas est prêt ou {{ {texte: "Le repas est prêt", volume: 8} }}'
                    : '5'
            }
          />
        </>
      )}
      {action === 'color' && (
        <>
          <Etiquette>Couleur</Etiquette>
          <Space size={4}>
            <InputNumber
              size="small"
              min={0}
              max={360}
              addonBefore="teinte"
              value={config.valeur?.teinte}
              disabled={disabled}
              onChange={(v) => maj({ valeur: { ...(config.valeur ?? {}), teinte: v ?? undefined } })}
            />
            <InputNumber
              size="small"
              min={0}
              max={100}
              addonBefore="sat."
              value={config.valeur?.saturation}
              disabled={disabled}
              onChange={(v) => maj({ valeur: { ...(config.valeur ?? {}), saturation: v ?? undefined } })}
            />
          </Space>
        </>
      )}
      <Checkbox checked={!!config.forcer} disabled={disabled} onChange={(e) => maj({ forcer: e.target.checked || undefined })}>
        <Typography.Text className="hr-petit">forcer (même si l’objet est déjà dans l’état demandé)</Typography.Text>
      </Checkbox>
    </Coquille>
  );
};

// ── Appareil : lecture ────────────────────────────────────────────────────────────────

const NoeudEtat: React.FC<PropsNoeud> = (p) => {
  const { config, maj, disabled } = useConfig(p.id);
  const cible = useCible(config.objet);
  const sortie = config.sortie ?? 'etat';
  return (
    <Coquille
      {...p}
      ouvertDefaut={!config.objet}
      alerte={config.objet && !cible.role ? `l’état n’est lu que pour un rôle de l’automatisme (objets.${config.objet} absent)` : null}
      resume={
        <span>
          lit <b>{cible.objet ? `${genre(cible.objet.genre).icone} ${cible.objet.nom}` : (config.objet ?? '?')}</b> → <code>{sortie}</code>
        </span>
      }
    >
      <Etiquette>Rôle à lire</Etiquette>
      <ChampObjet value={config.objet} onChange={(v) => maj({ objet: v })} disabled={disabled} />
      <Etiquette>Ranger l’état dans</Etiquette>
      <Input size="small" value={config.sortie} placeholder="etat" disabled={disabled} onChange={(e) => maj({ sortie: e.target.value })} />
    </Coquille>
  );
};

// ── Minuterie ─────────────────────────────────────────────────────────────────────────

const NoeudMinuterie: React.FC<PropsNoeud> = (p) => {
  const { config, maj, disabled } = useConfig(p.id);
  const annuler = !!config.annuler;
  return (
    <Coquille
      {...p}
      ouvertDefaut={!config.id}
      resume={
        annuler ? (
          <span>
            annule <b>« {config.id ?? '?'} »</b>
          </span>
        ) : (
          <span>
            démarre <b>« {config.id ?? '?'} »</b> dans {texteValeur(config.dans_s) || '?'} s
          </span>
        )
      }
    >
      <Etiquette>Nom de la minuterie</Etiquette>
      <Input size="small" value={config.id} placeholder="extinction" disabled={disabled} onChange={(e) => maj({ id: e.target.value })} />
      <Checkbox checked={annuler} disabled={disabled} onChange={(e) => maj({ annuler: e.target.checked || undefined })}>
        <Typography.Text className="hr-petit">annuler cette minuterie</Typography.Text>
      </Checkbox>
      {!annuler && (
        <>
          <Etiquette>Échéance en secondes</Etiquette>
          <ChampTexte value={config.dans_s} onChange={(v) => maj({ dans_s: v })} placeholder="600 ou {{ duree }}" disabled={disabled} />
        </>
      )}
      <Typography.Text type="secondary" className="hr-petit">
        À l’échéance, l’automatisme est relancé avec <code>declencheur.type = "minuterie"</code> et{' '}
        <code>declencheur.id</code>.
      </Typography.Text>
    </Coquille>
  );
};

// ── Variable ──────────────────────────────────────────────────────────────────────────

const NoeudVariable: React.FC<PropsNoeud> = (p) => {
  const { config, maj, disabled } = useConfig(p.id);
  const maison = config.portee === 'maison';
  return (
    <Coquille
      {...p}
      ouvertDefaut={!config.nom}
      resume={
        <span>
          <code>
            {maison ? 'maison' : 'variables'}.{config.nom ?? '?'}
          </code>{' '}
          = {texteValeur(config.valeur) || '?'}
        </span>
      }
    >
      <Radio.Group
        size="small"
        value={maison ? 'maison' : 'automatisme'}
        disabled={disabled}
        onChange={(e) => maj({ portee: e.target.value === 'maison' ? 'maison' : undefined })}
      >
        <Radio.Button value="automatisme">de l’automatisme</Radio.Button>
        <Radio.Button value="maison">de la maison</Radio.Button>
      </Radio.Group>
      <Etiquette>Nom</Etiquette>
      <Input size="small" value={config.nom} placeholder="dernier_reglage" disabled={disabled} onChange={(e) => maj({ nom: e.target.value })} />
      <Etiquette>Valeur</Etiquette>
      <ChampTexte value={config.valeur} onChange={(v) => maj({ valeur: v })} placeholder="{{ niveau }}" disabled={disabled} />
      <Typography.Text type="secondary" className="hr-petit">
        Gardée en base et rendue à l’évaluation suivante dans <code>{maison ? 'maison' : 'variables'}</code>.
      </Typography.Text>
    </Coquille>
  );
};

// ── Notification ──────────────────────────────────────────────────────────────────────

const NoeudNotification: React.FC<PropsNoeud> = (p) => {
  const { config, maj, disabled } = useConfig(p.id);
  const m = texteValeur(config.message);
  return (
    <Coquille {...p} ouvertDefaut={!m} resume={<span>✉ {m ? (m.length > 48 ? `${m.slice(0, 48)}…` : m) : 'message ?'}</span>}>
      <Etiquette>Message (bot Telegram)</Etiquette>
      <CodeEditor
        type="template"
        value={m}
        onChange={(t) => maj({ message: t })}
        placeholder="Lave-linge terminé ({{ objets.machine.energy_kwh }} kWh)"
        disabled={disabled}
        maxRows={6}
      />
    </Coquille>
  );
};

export const NOEUDS = [
  createJdmNode({
    kind: 'appareil.commande',
    displayName: 'Commander un appareil',
    shortDescription: 'Lampe ou prise : marche, arrêt, luminosité…',
    group: 'Maison',
    color: '#16a34a',
    icon: <ThunderboltOutlined />,
    generateNode: ({ index }) => ({ name: `commande${index}`, config: {} }),
    renderNode: NoeudCommande,
  }),
  createJdmNode({
    kind: 'appareil.etat',
    displayName: 'Lire un appareil',
    shortDescription: 'Ajoute l’état d’un rôle à la sortie',
    group: 'Maison',
    color: '#0891b2',
    icon: <EyeOutlined />,
    generateNode: ({ index }) => ({ name: `lecture${index}`, config: {} }),
    renderNode: NoeudEtat,
  }),
  createJdmNode({
    kind: 'minuterie',
    displayName: 'Minuterie',
    shortDescription: 'Relancer l’automatisme plus tard',
    group: 'Maison',
    color: '#ca8a04',
    icon: <ClockCircleOutlined />,
    generateNode: ({ index }) => ({ name: `minuterie${index}`, config: {} }),
    renderNode: NoeudMinuterie,
  }),
  createJdmNode({
    kind: 'variable',
    displayName: 'Variable',
    shortDescription: 'Mémoire de l’automatisme ou de la maison',
    group: 'Maison',
    color: '#7c3aed',
    icon: <NumberOutlined />,
    generateNode: ({ index }) => ({ name: `variable${index}`, config: {} }),
    renderNode: NoeudVariable,
  }),
  createJdmNode({
    kind: 'notification',
    displayName: 'Notification',
    shortDescription: 'Message par le bot Telegram',
    group: 'Maison',
    color: '#db6d28',
    icon: <BellOutlined />,
    generateNode: ({ index }) => ({ name: `notification${index}`, config: {} }),
    renderNode: NoeudNotification,
  }),
];

export const KINDS = NOEUDS.map((n) => n.kind);
