// Modèles proposés à la création d'un automatisme. Les liaisons (rôle → objet) sont choisies
// dans la fenêtre de création : rien n'est figé ici (décision de l'utilisateur du 17/12).

import delestage from '../../exemples/modele-delestage.json';
import extinction from '../../exemples/modele-extinction.json';
import finCycle from '../../exemples/modele-fin-cycle.json';
import froidNuit from '../../exemples/modele-froid-nuit.json';
import humidite from '../../exemples/modele-humidite.json';
import injoignable from '../../exemples/modele-injoignable.json';
import maisonVide from '../../exemples/modele-maison-vide.json';
import muet from '../../exemples/modele-muet.json';
import musiqueAmbiance from '../../exemples/modele-musique-ambiance.json';
import musiqueAnnonce from '../../exemples/modele-musique-annonce.json';
import musiqueArret from '../../exemples/modele-musique-arret.json';
import musiqueMontee from '../../exemples/modele-musique-montee.json';
import musiquePause from '../../exemples/modele-musique-pause.json';
import musiqueReveil from '../../exemples/modele-musique-reveil.json';
import musiqueSommeil from '../../exemples/modele-musique-sommeil.json';
import musiqueTelecommande from '../../exemples/modele-musique-telecommande.json';
import musiqueVolume from '../../exemples/modele-musique-volume.json';
import passage from '../../exemples/modele-passage.json';
import pileFaible from '../../exemples/modele-pile-faible.json';
import presenceLampe from '../../exemples/modele-presence-lampe.json';
import surplus from '../../exemples/modele-surplus.json';
import veilleuse from '../../exemples/modele-veilleuse.json';
import { renouvelerUuids } from './outils';
import type { Contenu, Declencheur, ProgrammeLm } from './types';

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
  /** Étage ou pièce demandé à la création (commande de groupe). */
  zone?: boolean;
  /** Plusieurs objets (rôles capteur1…N ou prise1…N) : proposé seulement depuis un besoin de
   *  la pré-liste, qui donne les objets et leurs déclencheurs. */
  liste?: boolean;
  creer: (p: ParamsModele) => Contenu;
};

export type ParamsModele = {
  id: string;
  nom: string;
  objets: Record<string, string>;
  canal?: number;
  touche?: number;
  zone?: string;
  declencheurs?: Declencheur[];
};

/** Remplace, partout dans le contenu, la zone d'exemple d'une commande de groupe. */
function remplacerZone(x: unknown, avant: string, apres: string): void {
  if (Array.isArray(x)) x.forEach((v) => remplacerZone(v, avant, apres));
  else if (x && typeof x === 'object') {
    const o = x as Record<string, unknown>;
    for (const [k, v] of Object.entries(o)) {
      if (k === 'zone' && v === avant) o[k] = apres;
      else remplacerZone(v, avant, apres);
    }
  }
}

/** Modèle tiré d'un exemple du dépôt (exemples/modele-*.json), vérifié par les tests du
 *  service : rôles reliés aux objets choisis, état observation. */
function depuisExemple(ex: unknown, zoneExemple?: string): Modele['creer'] {
  return (p) => {
    const c = JSON.parse(JSON.stringify(ex)) as Contenu;
    if (zoneExemple && p.zone) remplacerZone(c, zoneExemple, p.zone);
    c.santuario = {
      ...c.santuario,
      id: p.id,
      nom: p.nom,
      etat: 'observation',
      objets: p.objets,
      ...(p.declencheurs ? { declencheurs: p.declencheurs } : {}),
    };
    return c;
  };
}

const descr = (ex: { santuario: { description?: string } }) => ex.santuario.description ?? '';

const entree = (x: number, y: number) => ({ id: 'entree', type: 'inputNode', name: 'Entrée', position: { x, y }, content: {} });
const sortie = (x: number, y: number) => ({ id: 'sortie', type: 'outputNode', name: 'Sortie', position: { x, y }, content: {} });

/** Modèles musicaux : créés sans déclencheur, à ajouter ensuite dans les réglages. */
const ENCEINTE: RoleModele[] = [{ role: 'enceinte', libelle: 'Enceinte', genre: 'enceinte' }];

/** Programme tiré d'un exemple du dépôt : nouveaux identifiants de blocs, état observation. */
const depuisProgramme =
  (ex: unknown): Modele['creer'] =>
  ({ id, nom, objets }) => {
    const e = ex as Contenu;
    return {
      santuario: { ...e.santuario, id, nom, etat: 'observation', objets },
      programme: renouvelerUuids(e.programme as ProgrammeLm),
    } as unknown as Contenu;
  };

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
  {
    id: 'passage',
    nom: 'Passage (escalier) : deux détecteurs → deux lampes',
    description: descr(passage),
    roles: [
      { role: 'detecteur1', libelle: 'Détecteur, premier bout', genre: 'presence' },
      { role: 'detecteur2', libelle: 'Détecteur, second bout', genre: 'presence' },
      { role: 'lampe1', libelle: 'Lampe ou prise, premier bout', genre: 'lampe|prise' },
      { role: 'lampe2', libelle: 'Lampe ou prise, second bout', genre: 'lampe|prise' },
    ],
    creer: depuisExemple(passage),
  },
  {
    id: 'veilleuse',
    nom: 'Veilleuse',
    description: descr(veilleuse),
    roles: [{ role: 'lampe', libelle: 'Lampe', genre: 'lampe' }],
    creer: depuisExemple(veilleuse),
  },
  {
    id: 'extinction',
    nom: 'Extinction à heure fixe',
    description: descr(extinction),
    roles: [],
    zone: true,
    creer: depuisExemple(extinction, 'etage-3'),
  },
  {
    id: 'fin-cycle',
    nom: 'Fin de cycle → message',
    description: descr(finCycle),
    roles: [{ role: 'prise', libelle: 'Prise avec mesure de puissance', genre: 'prise' }],
    creer: depuisExemple(finCycle),
  },
  {
    id: 'froid-nuit',
    nom: 'Trop froid la nuit → message',
    description: descr(froidNuit),
    roles: [{ role: 'sonde', libelle: 'Sonde de température', genre: 'climat' }],
    creer: depuisExemple(froidNuit),
  },
  {
    id: 'humidite',
    nom: 'Humidité élevée → « aérer »',
    description: descr(humidite),
    roles: [{ role: 'sonde', libelle: 'Sonde d’humidité', genre: 'climat' }],
    creer: depuisExemple(humidite),
  },
  { id: 'injoignable', nom: 'Appareils injoignables → message', description: descr(injoignable), roles: [], liste: true, creer: depuisExemple(injoignable) },
  { id: 'pile-faible', nom: 'Pile faible → message', description: descr(pileFaible), roles: [], liste: true, creer: depuisExemple(pileFaible) },
  { id: 'muet', nom: 'Capteurs muets → message', description: descr(muet), roles: [], liste: true, creer: depuisExemple(muet) },
  { id: 'maison-vide', nom: 'Maison vide → message', description: descr(maisonVide), roles: [], liste: true, creer: depuisExemple(maisonVide) },
  {
    id: 'delestage',
    nom: 'Délestage la nuit',
    description: descr(delestage),
    roles: [{ role: 'batterie', libelle: 'Batterie (SOC)', genre: 'batterie' }],
    liste: true,
    creer: depuisExemple(delestage),
  },
  {
    id: 'surplus',
    nom: 'Marche sur surplus solaire',
    description: descr(surplus),
    roles: [
      { role: 'batterie', libelle: 'Batterie (SOC)', genre: 'batterie' },
      { role: 'mppt', libelle: 'Chargeurs solaires', genre: 'solaire' },
    ],
    liste: true,
    creer: depuisExemple(surplus),
  },
  { id: 'musique-ambiance', nom: 'Musique : ambiance selon l’heure', description: descr(musiqueAmbiance), roles: ENCEINTE, creer: depuisExemple(musiqueAmbiance) },
  { id: 'musique-reveil', nom: 'Musique : réveil progressif', description: descr(musiqueReveil), roles: ENCEINTE, creer: depuisExemple(musiqueReveil) },
  { id: 'musique-arret', nom: 'Musique : arrêt en douceur', description: descr(musiqueArret), roles: ENCEINTE, creer: depuisExemple(musiqueArret) },
  { id: 'musique-volume', nom: 'Musique : volume limité selon l’heure', description: descr(musiqueVolume), roles: ENCEINTE, creer: depuisExemple(musiqueVolume) },
  { id: 'musique-pause', nom: 'Musique : pause, puis reprise', description: descr(musiquePause), roles: ENCEINTE, creer: depuisExemple(musiquePause) },
  { id: 'musique-annonce', nom: 'Musique : annonce à voix haute', description: descr(musiqueAnnonce), roles: ENCEINTE, creer: depuisExemple(musiqueAnnonce) },
  { id: 'musique-telecommande', nom: 'Musique : télécommande (bouton ou molette)', description: descr(musiqueTelecommande), roles: ENCEINTE, creer: depuisExemple(musiqueTelecommande) },
];

/** Rôle d'une liste d'objets (capteur1…N, prise1…N) d'un modèle à plusieurs objets. */
export const ROLE_LISTE = /^(capteur|prise)\d+$/;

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
  { id: 'musique-montee', nom: 'Musique : départ progressif (curseurs)', description: descr(musiqueMontee), roles: ENCEINTE, creer: depuisProgramme(musiqueMontee) },
  { id: 'musique-sommeil', nom: 'Musique : minuterie de sommeil (curseurs)', description: descr(musiqueSommeil), roles: ENCEINTE, creer: depuisProgramme(musiqueSommeil) },
];
