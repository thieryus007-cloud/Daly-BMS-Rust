// Bibliothèque musicale du banc : titres inventés, formes relevées dans la maison (docs/dashboards/ecrans/08-musique.md § 4).
const ALBUMS = ['Aube', 'Brume', 'Cascade', 'Delta', 'Écume', 'Falaise', 'Galets', 'Houle', 'Îlot', 'Jetée'];
const ECOUTES = [['Marée basse', 11, 'Houle'], ['Marée basse', 11, 'Houle'], ['Lanterne', 12, 'Delta'], ['Un titre au nom si long qu’il ne tient pas sur une seule ligne du téléphone', 13, 'Aube'], ['Sillage', 14, 'Delta'], ['Perdu', null, null], ['Embruns', 15, 'Écume'], ['Rive', 16, 'Brume'], ['Ancre', 17, 'Brume'], ['Quai', 18, 'Jetée']];
const AUTO = [['mix', 'Mix du jour', 'Ce que vous écoutez, mélangé', 40], ['favoris', 'Favoris', 'Les titres au cœur', 12], ['heure', 'À cette heure-ci', 'Ce qui passe d’habitude maintenant', 25], ['jamais', 'Jamais écoutés', 'À découvrir', 0]];

export function bibliotheque(jeu) {
  const API = '/musique/api/v1/musique', s = () => Math.floor(jeu.ts / 1000);
  const ecoutes = () => ECOUTES.map(([titre, titre_id, album], i) => ({ titre, titre_id, album, artiste: titre_id % 5 ? 'Les Marins' : null, debut_ts: s() - 600 - i * 5400 }));
  return {
    [`${API}/listes`]: () => ({ auto: AUTO.map(([cle, nom, contenu, titres]) => ({ cle, nom, contenu, titres })), listes: [{ id: 1, nom: 'Dimanche matin', titres: 1, maj_ts: s() }] }),
    [`${API}/albums`]: () => ({ albums: ALBUMS.map((album, i) => ({ id: i + 1, album, artiste: i % 4 === 3 ? null : 'Les Marins', titres: 8 + i, annee: 2000 + i, pochette_de: i % 3 === 2 ? null : 100 + i })) }),
    [`${API}/historique`]: q => ({ ecoutes: ecoutes().slice(0, Number(q.searchParams.get('limite') ?? 50)) }),
  };
}
