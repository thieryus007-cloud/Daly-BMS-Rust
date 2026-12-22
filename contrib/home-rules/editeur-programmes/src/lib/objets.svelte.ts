// Catalogue des objets de la maison et lieux, lus sur le service ; relus à la demande.
import type { Lieux, Objet } from './Catalogue';

class CatalogueObjets {
  objets = $state<Objet[]>([]);
  lieux = $state<Lieux | null>(null);
  erreur = $state<string | null>(null);

  parId(id: string | undefined): Objet | undefined {
    return id ? this.objets.find((o) => o.id === id) : undefined;
  }

  async charger() {
    try {
      const [o, l] = await Promise.all([
        fetch('/api/objets').then((r) => (r.ok ? r.json() : Promise.reject(new Error(`objets : HTTP ${r.status}`)))),
        fetch('/api/lieux').then((r) => (r.ok ? r.json() : null)).catch(() => null),
      ]);
      this.objets = o;
      this.lieux = l;
      this.erreur = null;
    } catch (e) {
      this.erreur = e instanceof Error ? e.message : String(e);
    }
  }
}

export const catalogue = new CatalogueObjets();
