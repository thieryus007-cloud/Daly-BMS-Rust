// Liste de choix ouverte sous une broche (dessinée au niveau de la page : le cadre d'un bloc
// coupe ce qui dépasse).
export interface Option {
  valeur: string;
  libelle: string;
  detail?: string;
}

export interface ChoixOuvert {
  x: number;
  y: number;
  titre: string;
  options: Option[];
  choisir: (v: string) => void;
  /** Saisie libre (champ texte du bloc), si proposée. */
  saisir?: () => void;
}

class Choix {
  ouvert = $state<ChoixOuvert | null>(null);
  fermer() {
    this.ouvert = null;
  }
}

export const choix = new Choix();
