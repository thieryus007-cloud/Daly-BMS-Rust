// Importé en premier.
//
// La page est servie en http:// sur le réseau local : ce n'est pas un « contexte sécurisé »,
// et le navigateur n'y fournit pas `crypto.randomUUID()`. L'éditeur GoRules s'en sert pour
// créer nœuds, arêtes et lignes de table. `crypto.getRandomValues()`, lui, reste disponible.
if (typeof crypto !== 'undefined' && typeof (crypto as any).randomUUID !== 'function') {
  (crypto as any).randomUUID = () => {
    const o = crypto.getRandomValues(new Uint8Array(16));
    o[6] = (o[6] & 0x0f) | 0x40;
    o[8] = (o[8] & 0x3f) | 0x80;
    const h = Array.from(o, (b) => b.toString(16).padStart(2, '0')).join('');
    return `${h.slice(0, 8)}-${h.slice(8, 12)}-${h.slice(12, 16)}-${h.slice(16, 20)}-${h.slice(20)}`;
  };
}

export {};
