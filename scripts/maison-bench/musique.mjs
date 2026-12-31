// Bibliothèque musicale du banc : titres inventés, formes relevées dans la maison (docs/dashboards/ecrans/08-musique.md § 4).
const ALBUMS = ['Aube', 'Brume', 'Cascade', 'Delta', 'Écume', 'Falaise', 'Galets', 'Houle', 'Îlot', 'Jetée'];
const ECOUTES = [['Marée basse', 11, 'Houle'], ['Marée basse', 11, 'Houle'], ['Lanterne', 12, 'Delta'], ['Un titre au nom si long qu’il ne tient pas sur une seule ligne du téléphone', 13, 'Aube'], ['Sillage', 14, 'Delta'], ['Perdu', null, null], ['Embruns', 15, 'Écume'], ['Rive', 16, 'Brume'], ['Ancre', 17, 'Brume'], ['Quai', 18, 'Jetée']];
const AUTO = [['mix', 'Mix du jour', 'Ce que vous écoutez, mélangé', 40], ['favoris', 'Favoris', 'Les titres au cœur', 12], ['heure', 'À cette heure-ci', 'Ce qui passe d’habitude maintenant', 25], ['jamais', 'Jamais écoutés', 'À découvrir', 0]];

const FILE = ['Break the Night', 'Deuxième titre', 'Phare', 'Bouée', 'Amarre'], PAROLES = Array.from({ length: 40 }, (_, i) => ({ ms: 60000 + i * 4000, texte: i % 7 === 6 ? '' : `Ligne ${i + 1} de la chanson inventée` }));
const API = '/musique/api/v1/musique', mots = { etat: 'synchro', texte: null, lignes: PAROLES, decalage_ms: 0 };
const laFile = jeu => (jeu.file ??= FILE.map((titre, i) => ({ adresse: `banc:${i + 1}`, id: i + 1, titre, artiste: i % 2 ? 'Les Marins' : null, duree_ms: 180000 + i * 7000 })));
const listes = jeu => (jeu.listes ??= [{ id: 1, nom: 'Dimanche matin', titres: 1, contenu: [99] }]);

/** Ce que change une commande du lecteur, en plus de celles de `amont.mjs` ; la file bouge au même moment. */
export function effet(jeu, action, corps) {
  const f = laFile(jeu), l = jeu.docs.lecteur, k = corps.piste - 1;
  if (action === 'retirer' && f[k]?.adresse === corps.adresse) f.splice(k, 1);
  if (action === 'deplacer' && f[k]?.adresse === corps.adresse) f.splice(corps.devant - 1, 0, ...f.splice(k, 1));
  const choisi = action === 'aller' ? f[k] : null;
  return { position: { position_ms: corps.position_ms }, mode: { aleatoire: corps.aleatoire, repetition: corps.repetition }, restaurer: { a_restaurer: false }, aller: choisi && { piste: k + 1, etat: 'lecture', position_ms: 0, duree_ms: choisi.duree_ms, titre: { ...l.titre, id: choisi.id, titre: choisi.titre, artiste: choisi.artiste } } };
}
/** Copies d'un titre : deux fichiers, un fichier, ou YouTube Music seul (titre 2). */
const copies = id => ({ titre: FILE[id - 1] ?? 'Titre lancé', artiste: null, jours: 30, copies: id === 2 ? [{ source: 'youtube', fichier: null, octets: 0 }] : [{ source: 'nvme', fichier: 'a.flac', octets: 31e6 }, ...(id === 1 ? [{ source: 'data500', fichier: 'b.mp3', octets: 9e6 }] : [])] });
const joue = (jeu, x, piste) => Object.assign(jeu.docs.lecteur, { piste, titre: x ? { ...jeu.docs.lecteur.titre, id: x.id, titre: x.titre, artiste: x.artiste } : null });
/** Favori, listes, décalage des paroles, suppression : mêmes chemins que santuario-musique. Forme : [route, [objet, effet, délai, refus, réponse]]. */
export const rangements = (jeu, dire) => [
  [/\/titres\/(\d+)\/favori$/, ([, id], { favori }) => ['musique:enceinte', () => { if (jeu.docs.lecteur.titre?.id === Number(id)) jeu.docs.lecteur.titre.favori = favori; }, 0]],
  [/\/titres\/(\d+)\/paroles$/, (_, { decalage_ms }) => ['paroles', () => { mots.decalage_ms = decalage_ms; }, 0]],
  // Comme le vrai service : le titre quitte la file, le suivant prend sa place.
  [/\/titres\/(\d+)\/supprimer$/, ([, n]) => { const id = Number(n), f = laFile(jeu), i = f.findIndex(x => x.id === id); return ['musique:enceinte', () => { (jeu.jetes ??= {})[id] = [i, ...f.splice(i, 1)]; if (jeu.docs.lecteur.titre?.id === id) joue(jeu, f[i], i + 1); dire(); }, 0, i < 0 && 'ce titre n’est plus dans la bibliothèque', { corbeille: id, titre: copies(id).titre }]; }],
  [/\/corbeille\/(\d+)\/remettre$/, ([, n]) => ['musique:enceinte', () => { delete jeu.jetes[Number(n)]; }, 0, !jeu.jetes?.[Number(n)] && 'ce morceau n’est plus dans la corbeille', { remis: Number(n) }]],
  [/\/musique\/listes\/(\d+)$/, ([, id], { titres }) => { const l = listes(jeu).find(x => x.id === Number(id)), neufs = titres.filter(t => !l.contenu.includes(t)); return ['listes', () => { l.contenu.push(...neufs); l.titres = l.contenu.length; }, 0, null, { ajoutes: neufs.length }]; }],
  [/\/musique\/listes$/, (_, { nom, titres }) => { const pris = listes(jeu).some(x => x.nom === nom); return ['listes', () => { listes(jeu).push({ id: listes(jeu).length + 1, nom, titres: titres.length, contenu: titres }); }, 0, pris && `la liste « ${nom} » existe déjà`, { ajoutes: titres.length }]; }],
];

export function bibliotheque(jeu) {
  const s = () => Math.floor(jeu.ts / 1000);
  const ecoutes = () => ECOUTES.map(([titre, titre_id, album], i) => ({ titre, titre_id, album, artiste: titre_id % 5 ? 'Les Marins' : null, debut_ts: s() - 600 - i * 5400 }));
  return {
    [`${API}/listes`]: () => ({ auto: AUTO.map(([cle, nom, contenu, titres]) => ({ cle, nom, contenu, titres })), listes: listes(jeu).map(({ id, nom, titres }) => ({ id, nom, titres, maj_ts: s() })) }),
    [`${API}/lecteur/file`]: () => ({ file: laFile(jeu).map((x, i) => ({ piste: i + 1, ...x })) }),
    ...Object.fromEntries([1, 2, 3, 4, 5].map(n => [`${API}/titres/${n}/paroles`, () => (n === 3 ? { etat: 'absentes', texte: null, lignes: [], decalage_ms: 0 } : mots)])),
    ...Object.fromEntries([1, 2, 3, 4, 5].map(n => [`${API}/titres/${n}/copies`, () => copies(n)])),
    [`${API}/albums`]: () => ({ albums: ALBUMS.map((album, i) => ({ id: i + 1, album, artiste: i % 4 === 3 ? null : 'Les Marins', titres: 8 + i, annee: 2000 + i, pochette_de: i % 3 === 2 ? null : 100 + i })) }),
    [`${API}/historique`]: q => ({ ecoutes: ecoutes().slice(0, Number(q.searchParams.get('limite') ?? 50)) }),
  };
}
