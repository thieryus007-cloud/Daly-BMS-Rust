// Modèles proposés à la création d'un automatisme. Les liaisons (rôle → objet) sont choisies
// dans la fenêtre de création : rien n'est figé ici (décision de l'utilisateur du 17/12).

import type { Contenu } from './types';

export type RoleModele = { role: string; libelle: string; genre: string; molette?: boolean };

export type Modele = {
  id: string;
  nom: string;
  description: string;
  roles: RoleModele[];
  /** Canal de molette demandé à la création (molette BILRESA). */
  canal?: boolean;
  creer: (p: { id: string; nom: string; objets: Record<string, string>; canal?: number }) => Contenu;
};

const entree = (x: number, y: number) => ({ id: 'entree', type: 'inputNode', name: 'Entrée', position: { x, y }, content: {} });
const sortie = (x: number, y: number) => ({ id: 'sortie', type: 'outputNode', name: 'Sortie', position: { x, y }, content: {} });

export const MODELES: Modele[] = [
  {
    id: 'vide',
    nom: 'Vide',
    description: 'Entrée et sortie seulement : rôles, déclencheurs et graphe à construire.',
    roles: [],
    creer: ({ id, nom }) => ({
      santuario: { id, nom, etat: 'observation', execution: 'file', objets: {}, declencheurs: [], tests: [] },
      nodes: [entree(0, 160), sortie(520, 160)],
      edges: [{ id: 'e1', sourceId: 'entree', targetId: 'sortie', type: 'edge' }],
    }),
  },
  {
    id: 'bouton-lampe',
    nom: 'Bouton → marche/arrêt',
    description: 'Un appui sur le bouton bascule la lampe ou la prise.',
    roles: [
      { role: 'bouton', libelle: 'Bouton', genre: 'bouton' },
      { role: 'lampe', libelle: 'Lampe ou prise', genre: 'lampe|prise' },
    ],
    creer: ({ id, nom, objets }) => ({
      santuario: {
        id,
        nom,
        etat: 'observation',
        execution: 'file',
        objets,
        declencheurs: [{ type: 'evenement', objet: 'bouton', geste: 'appui' }],
        tests: [
          {
            nom: 'appui : bascule',
            entree: { declencheur: { geste: 'appui' }, objets: { lampe: { disponible: true, on: false } } },
            attendu: { actions: [{ objet: 'lampe', action: 'toggle' }] },
          },
        ],
      },
      nodes: [
        entree(0, 160),
        {
          id: 'basculer',
          type: 'customNode',
          name: 'Basculer',
          position: { x: 280, y: 160 },
          content: { kind: 'appareil.commande', config: { objet: 'lampe', action: 'toggle' } },
        },
        sortie(560, 160),
      ],
      edges: [
        { id: 'e1', sourceId: 'entree', targetId: 'basculer', type: 'edge' },
        { id: 'e2', sourceId: 'basculer', targetId: 'sortie', type: 'edge' },
      ],
    }),
  },
  {
    id: 'molette-lampe',
    nom: 'Molette → lampe (luminosité)',
    description:
      'Molette BILRESA, un canal : rotation horaire +5 % par cran, antihoraire −5 % (entre 1 et 100 %), appui central marche/arrêt.',
    roles: [
      { role: 'molette', libelle: 'Molette', genre: 'bouton', molette: true },
      { role: 'lampe', libelle: 'Lampe', genre: 'lampe' },
    ],
    canal: true,
    creer: ({ id, nom, objets, canal }) => ({
      santuario: {
        id,
        nom,
        description:
          'Rotation horaire : +5 % par cran ; antihoraire : −5 % par cran (entre 1 et 100 %) ; appui central : marche/arrêt.',
        etat: 'observation',
        execution: 'file',
        objets,
        declencheurs: [{ type: 'evenement', objet: 'molette', canal: canal ?? 1 }],
        tests: [
          {
            nom: '3 crans dans le sens horaire depuis 32 %',
            entree: {
              declencheur: { geste: 'rotation_horaire', crans: 3 },
              objets: { lampe: { disponible: true, on: true, brightness_pct: 32 } },
            },
            attendu: { actions: [{ objet: 'lampe', action: 'brightness', valeur: 47 }] },
          },
          {
            nom: '2 crans dans l’autre sens depuis 5 % : plancher à 1 %',
            entree: {
              declencheur: { geste: 'rotation_antihoraire', crans: 2 },
              objets: { lampe: { disponible: true, on: true, brightness_pct: 5 } },
            },
            attendu: { actions: [{ objet: 'lampe', action: 'brightness', valeur: 1 }] },
          },
          {
            nom: 'appui central : marche/arrêt',
            entree: { declencheur: { geste: 'appui' }, objets: { lampe: { disponible: true, on: false } } },
            attendu: { actions: [{ objet: 'lampe', action: 'toggle' }] },
          },
        ],
      },
      nodes: [
        entree(0, 160),
        {
          id: 'geste',
          type: 'decisionTableNode',
          name: 'Geste',
          position: { x: 260, y: 160 },
          content: {
            hitPolicy: 'first',
            inputs: [{ id: 'g', name: 'Geste', field: 'declencheur.geste' }],
            outputs: [
              { id: 'c', name: 'Commande', field: 'commande' },
              { id: 'p', name: 'Pas (%)', field: 'pas' },
            ],
            rules: [
              { _id: 'r1', g: '"rotation_horaire"', c: '"brightness"', p: '5' },
              { _id: 'r2', g: '"rotation_antihoraire"', c: '"brightness"', p: '-5' },
              { _id: 'r3', g: '"appui"', c: '"toggle"', p: '0' },
            ],
            passThrough: true,
            inputField: null,
            outputPath: null,
            executionMode: 'single',
          },
        },
        {
          id: 'niveau',
          type: 'expressionNode',
          name: 'Niveau',
          position: { x: 520, y: 160 },
          content: {
            expressions: [
              {
                id: 'n',
                key: 'niveau',
                value:
                  'max([1, min([100, (objets.lampe.brightness_pct ?? 0) + (pas ?? 0) * (declencheur.crans ?? 1)])])',
              },
            ],
            passThrough: true,
            inputField: null,
            outputPath: null,
            executionMode: 'single',
          },
        },
        {
          id: 'aiguillage',
          type: 'switchNode',
          name: 'Aiguillage',
          position: { x: 780, y: 160 },
          content: {
            hitPolicy: 'first',
            statements: [
              { id: 's-lum', condition: 'commande == "brightness"', isDefault: false },
              { id: 's-bas', condition: 'commande == "toggle"', isDefault: false },
            ],
          },
        },
        {
          id: 'regler',
          type: 'customNode',
          name: 'Régler la luminosité',
          position: { x: 1040, y: 80 },
          content: { kind: 'appareil.commande', config: { objet: 'lampe', action: 'brightness', valeur: '{{ niveau }}' } },
        },
        {
          id: 'basculer',
          type: 'customNode',
          name: 'Basculer',
          position: { x: 1040, y: 240 },
          content: { kind: 'appareil.commande', config: { objet: 'lampe', action: 'toggle' } },
        },
        sortie(1300, 160),
      ],
      edges: [
        { id: 'e1', sourceId: 'entree', targetId: 'geste', type: 'edge' },
        { id: 'e2', sourceId: 'geste', targetId: 'niveau', type: 'edge' },
        { id: 'e3', sourceId: 'niveau', targetId: 'aiguillage', type: 'edge' },
        { id: 'e4', sourceId: 'aiguillage', sourceHandle: 's-lum', targetId: 'regler', type: 'edge' },
        { id: 'e5', sourceId: 'aiguillage', sourceHandle: 's-bas', targetId: 'basculer', type: 'edge' },
        { id: 'e6', sourceId: 'regler', targetId: 'sortie', type: 'edge' },
        { id: 'e7', sourceId: 'basculer', targetId: 'sortie', type: 'edge' },
      ],
    }),
  },
];
