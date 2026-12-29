import { describe, expect, it } from 'vitest';
import { chercher, entree, indexer, ONGLETS, sansTexte, type Fixes } from './recherche';
import { ECRANS, livre } from './routes';
import type { Automatisme, Genre, Objet, Registre } from './types';

const objet = (id: string, genre: Genre, court: string, lieu: string, nom = court, x: Partial<Objet> = {}): Objet => ({ id, nom, court, lieu, genre, points: [], protege: false, intermittent: false, masque: false, hors_piece: false, page: null, ...x });
const auto = (id: string, nom: string, theme: Automatisme['theme']): Automatisme => ({ id, nom, phrase: '', description: '', genre: 'graphe', etat: 'actif', theme, prioritaire: false, brouillon: false, suspendu: null, erreur: null, dernier: null, prochain: null, objets: [], reglages: false, sans_geste: false, pausable: false, pause: null });
const zone = (id: string, nom: string, court: string, etage: string | null = 'etage-3') => ({ id, nom, court, etage, exterieur: etage === null });
const registre: Registre = {
  etages: [{ id: 'etage-3', nom: 'Étage 3', niveau: 3 }, { id: 'etage-2', nom: 'Étage 2', niveau: 2 }],
  zones: [zone('c1', 'Chambre 1', 'Chambre 1'), zone('c2', 'Chambre 2', 'Chambre 2'), zone('sdb3', 'Salle de bain', 'Bain 3'), zone('cui3', 'Cuisine', 'Cuisine 3'), zone('sdb2', 'Salle de bain', 'Bain 2', 'etage-2'), zone('esc', 'Escalier 1', 'Escalier 1', null)],
  objets: [
    objet('matter:2', 'lampe', 'Chambre 1', 'c1'), objet('matter:12', 'climat', 'Chambre 1', 'c1'), objet('matter:6', 'lampe', 'Chambre 2', 'c2'), objet('matter:18', 'lampe', 'Bain 3', 'sdb3'), objet('toshiba:Shorai-33', 'clim', 'Shorai-33', 'cui3'), objet('toshiba:Shorai-31', 'clim', 'Shorai-31', 'c1'),
    objet('matter:8', 'prise', 'Frigo 3', 'cui3', 'Frigo 3'), objet('lg:1', 'eau', 'Eau chaude', 'sdb3'), objet('bms:1', 'batterie', '360 Ah', 'cui3'), objet('x:1', 'prise', 'Cachée', 'c1', 'Cachée', { masque: true }),
  ],
};
const fixes: Fixes = {
  ecrans: ECRANS.filter((e) => e.rail || e.plus), pages: [['Énergie', [['BMS', ':8080/dashboard/bms/1']]], ['Diagnostic', [['Grafana', ':3000']]]],
  actions: [['eteindre', 'Tout éteindre', '3 lampes allumées', 'lightbulb'], ['theme', 'Passer en thème sombre', 'Cet appareil', 'moon']],
};
const index = indexer(registre, [auto('veilleuse-nanoleaf', 'Veilleuse', 'lumieres'), auto('shorai-33-programme', 'Shorai-33, cuisine', 'climatisation'), auto('molette-b1', 'Molette B1, chambre 1', 'lumieres')], fixes);
const premier = (q: string) => chercher(q, index)[0]?.cle;

describe('recherche', () => {
  it('le bon résultat vient en tête', () => {
    for (const [q, cle] of [['lampe chambre 1', 'appareil:matter:2'], ['lampe de la chambre 1', 'appareil:matter:2'], ['sdb', 'piece:sdb2'], ['salle de b', 'piece:sdb2'], ['clim cuisine', 'appareil:toshiba:Shorai-33'], ['tout éteindre', 'action:eteindre'], ['TOUT ETEINDRE', 'action:eteindre'],
      ['chambre 2', 'piece:c2'], ['batteries', 'ecran:/energie/batteries'], ['veilleuse', 'automatisme:veilleuse-nanoleaf'], ['grafana', 'page::3000'], ['réfrigérateur', 'appareil:matter:8'], ['ballon', 'appareil:lg:1'], ['securite', 'ecran:/securite']]) expect([q, premier(q)]).toEqual([q, cle]);
  });
  it('tous les mots, et des nombres entiers', () => {
    expect(chercher('clim chambre 2', index)).toEqual([]);
    expect(chercher('chambre 1', index).some((x) => x.id === 'matter:6')).toBe(false);
    expect(chercher('shorai 2', index)).toEqual([]);
    expect([chercher('', index), chercher('  ', index), chercher('zzz', index)]).toEqual([[], [], []]);
    expect(chercher('cachée', index)).toEqual([]);
  });
  it('champ vide : derniers choix, puis écrans', () => {
    const l = sansTexte(index, ['piece:c1', 'piece:disparue']);
    expect(l[0].cle).toBe('piece:c1'); expect(l.slice(1).every((x) => x.genre === 'ecran')).toBe(true); expect(l).toHaveLength(9);
  });
  it('chaque onglet nommé existe', () => { for (const [c] of ONGLETS) expect(livre(c)).toBe(true); });
  it('moins de 16 ms sur une maison deux fois plus grande', () => {
    const grand = Array.from({ length: 200 }, (_, i) => entree(i % 3 ? 'appareil' : 'automatisme', `x${i}`, `Lampe ${i} salle de bain`, `Étage ${i % 5}, chambre ${i % 7}`, 'plug')), t = performance.now();
    for (let i = 0; i < 20; i++) chercher('lampe chambre 1', grand);
    expect((performance.now() - t) / 20).toBeLessThan(16);
  });
});
