// Modèles proposés à la création d'un automatisme. Les liaisons (rôle → objet) sont choisies
// dans la fenêtre de création : rien n'est figé ici (décision de l'utilisateur du 17/12).

import presenceLampe from '../../exemples/modele-presence-lampe.json';
import { renouvelerUuids } from './outils';
import type { Contenu, ProgrammeLm } from './types';

export type RoleModele = { role: string; libelle: string; genre: string; molette?: boolean };

export type Modele = {
  id: string;
  nom: string;
  description: string;
  roles: RoleModele[];
  /** Canal de molette demandé à la création (molette BILRESA). */
  canal?: boolean;
  /** Touche du bouton demandée à la création (0 : toutes les touches). */
  touche?: boolean;
  creer: (p: { id: string; nom: string; objets: Record<string, string>; canal?: number; touche?: number }) => Contenu;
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
    description:
      'Un appui sur le bouton (toutes les touches, ou la touche choisie) bascule la lampe ou la prise. Un autre bouton, ou une autre touche : dupliquer, puis changer le bouton et la touche.',
    roles: [
      { role: 'bouton', libelle: 'Bouton', genre: 'bouton' },
      { role: 'lampe', libelle: 'Lampe ou prise', genre: 'lampe|prise' },
    ],
    touche: true,
    creer: ({ id, nom, objets, touche }) => {
      const basculer = {
        id: 'basculer',
        type: 'customNode',
        name: 'Basculer',
        position: { x: touche ? 540 : 280, y: 160 },
        content: { kind: 'appareil.commande', config: { objet: 'lampe', action: 'toggle' } },
      };
      const appui = (bouton: number) => ({ declencheur: { geste: 'appui', bouton }, objets: { lampe: { disponible: true, on: false } } });
      if (!touche) {
        return {
          santuario: {
            id,
            nom,
            etat: 'observation',
            execution: 'file',
            objets,
            declencheurs: [{ type: 'evenement', objet: 'bouton', geste: 'appui' }],
            tests: [{ nom: 'appui : bascule', entree: appui(1), attendu: { actions: [{ objet: 'lampe', action: 'toggle' }] } }],
          },
          nodes: [entree(0, 160), basculer, sortie(560, 160)],
          edges: [
            { id: 'e1', sourceId: 'entree', targetId: 'basculer', type: 'edge' },
            { id: 'e2', sourceId: 'basculer', targetId: 'sortie', type: 'edge' },
          ],
        };
      }
      const autre = touche === 1 ? 2 : 1;
      return {
        santuario: {
          id,
          nom,
          description: `Appui sur la touche ${touche} du bouton : bascule la lampe ou la prise ; les autres touches ne font rien ici.`,
          etat: 'observation',
          execution: 'file',
          objets,
          declencheurs: [{ type: 'evenement', objet: 'bouton', geste: 'appui' }],
          tests: [
            { nom: `appui sur la touche ${touche} : bascule`, entree: appui(touche), attendu: { actions: [{ objet: 'lampe', action: 'toggle' }] } },
            { nom: `appui sur la touche ${autre} : rien`, entree: appui(autre), attendu: { actions: [] } },
          ],
        },
        nodes: [
          entree(0, 160),
          {
            id: 'touche',
            type: 'switchNode',
            name: `Touche ${touche} ?`,
            position: { x: 270, y: 160 },
            content: { hitPolicy: 'first', statements: [{ id: 't', condition: `declencheur.bouton == ${touche}`, isDefault: false }] },
          },
          basculer,
          sortie(820, 160),
        ],
        edges: [
          { id: 'e1', sourceId: 'entree', targetId: 'touche', type: 'edge' },
          { id: 'e2', sourceId: 'touche', sourceHandle: 't', targetId: 'basculer', type: 'edge' },
          { id: 'e3', sourceId: 'basculer', targetId: 'sortie', type: 'edge' },
        ],
      };
    },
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
  {
    id: 'presence-lampe',
    nom: 'Présence → lampe',
    description:
      'Présence et moins de 30 lx : allumer ; personne pendant 15 min : éteindre (seuil et délai à changer dans le graphe). Avec des curseurs : programme Logic-Mesh, modèle « Présence → lampe ».',
    roles: [
      { role: 'presence', libelle: 'Détecteur de présence', genre: 'presence' },
      { role: 'lampe', libelle: 'Lampe ou prise', genre: 'lampe|prise' },
    ],
    creer: ({ id, nom, objets }) => {
      const cas = (n: string, occupied: boolean, lx: number, on: boolean, actions: { objet: string; action: string }[]) => ({
        nom: n,
        entree: {
          declencheur: { type: 'etat', cle: 'occupied', valeur: occupied },
          objets: { presence: { disponible: true, occupied, illuminance_lx: lx }, lampe: { disponible: true, on } },
        },
        attendu: { actions },
      });
      return {
        santuario: {
          id,
          nom,
          description: 'Présence détectée et moins de 30 lx : allumer. Aucune présence pendant 15 min : éteindre.',
          etat: 'observation',
          execution: 'file',
          objets,
          declencheurs: [
            { type: 'etat', objet: 'presence', cle: 'occupied', egal: true },
            { type: 'etat', objet: 'presence', cle: 'occupied', egal: false, pendant_s: 900 },
          ],
          tests: [
            cas('arrivée dans le noir : allumer', true, 0, false, [{ objet: 'lampe', action: 'on' }]),
            cas('arrivée en plein jour : rien', true, 200, false, []),
            cas('personne depuis 15 min : éteindre', false, 0, true, [{ objet: 'lampe', action: 'off' }]),
          ],
        },
        nodes: [
          entree(0, 140),
          {
            id: 'passage',
            type: 'switchNode',
            name: 'Arrivée ou départ ?',
            position: { x: 260, y: 140 },
            content: {
              hitPolicy: 'first',
              statements: [
                { id: 'arrivee', condition: 'declencheur.valeur == true and (objets.presence.illuminance_lx ?? 0) < 30', isDefault: false },
                { id: 'depart', condition: 'declencheur.valeur == false', isDefault: false },
              ],
            },
          },
          {
            id: 'allumer',
            type: 'customNode',
            name: 'Allumer',
            position: { x: 540, y: 60 },
            content: { kind: 'appareil.commande', config: { objet: 'lampe', action: 'on' } },
          },
          {
            id: 'eteindre',
            type: 'customNode',
            name: 'Éteindre',
            position: { x: 540, y: 220 },
            content: { kind: 'appareil.commande', config: { objet: 'lampe', action: 'off' } },
          },
          sortie(800, 140),
        ],
        edges: [
          { id: 'e1', sourceId: 'entree', targetId: 'passage', type: 'edge' },
          { id: 'e2', sourceId: 'passage', sourceHandle: 'arrivee', targetId: 'allumer', type: 'edge' },
          { id: 'e3', sourceId: 'passage', sourceHandle: 'depart', targetId: 'eteindre', type: 'edge' },
          { id: 'e4', sourceId: 'allumer', targetId: 'sortie', type: 'edge' },
          { id: 'e5', sourceId: 'eteindre', targetId: 'sortie', type: 'edge' },
        ],
      };
    },
  },
];

/** Modèles proposés à la création d'un programme Logic-Mesh (curseurs, cases et voyants
 *  compris). Le programme d'un modèle vient d'un exemple du dépôt vérifié par les tests du
 *  service (exemples/modele-*.json) ; ses blocs reçoivent de nouveaux identifiants. */
export const MODELES_PROGRAMMES: Modele[] = [
  {
    id: 'vide',
    nom: 'Vide',
    description: 'Programme sans bloc : à construire dans l’éditeur.',
    roles: [],
    creer: ({ id, nom }) =>
      ({
        santuario: { id, nom, etat: 'observation', objets: {} },
        programme: { version: 1, name: nom, blocks: {}, links: {} },
      }) as unknown as Contenu,
  },
  {
    id: 'presence-lampe',
    nom: 'Présence → lampe',
    description:
      'Présence et allumage permis (sous le curseur « Allumer sous », 30 lx, ou case « Seulement s’il fait sombre » décochée) : allumer ; plus de présence pendant le curseur « Éteindre après » (15 min) : éteindre. Voyants présence, lampe, allumage permis.',
    roles: [
      { role: 'presence', libelle: 'Détecteur de présence', genre: 'presence' },
      { role: 'lampe', libelle: 'Lampe ou prise', genre: 'lampe|prise' },
    ],
    creer: ({ id, nom, objets }) =>
      ({
        santuario: { ...presenceLampe.santuario, id, nom, etat: 'observation', objets },
        programme: renouvelerUuids(presenceLampe.programme as unknown as ProgrammeLm),
      }) as unknown as Contenu,
  },
];
