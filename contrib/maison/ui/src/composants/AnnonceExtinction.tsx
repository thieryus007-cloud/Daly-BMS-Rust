import { annulerExtinction, useExtinction } from '../extinction';
import { Icone } from './Icone';

/** Ce que « Tout éteindre » a fait, sur l'écran où l'on est. */
export function AnnonceExtinction() {
  const e = useExtinction();
  return e && <div className="annonce" role="status"><Icone nom="lightbulb" /><span>{e.texte}</span>{e.eteintes.length > 0 && <button type="button" onClick={annulerExtinction}>Annuler</button>}</div>;
}
