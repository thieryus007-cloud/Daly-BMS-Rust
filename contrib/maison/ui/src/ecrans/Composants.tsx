import { Carte } from '../composants/Carte';
import { Entete } from '../composants/Entete';
import { Tuile } from '../composants/Tuile';
import { TuileVue, type Presentation } from '../composants/TuileVue';
import { useObjet, usePoint } from '../crochets';
import { puissance } from '../format';

/** Banc visuel, hors navigation : les treize états d'une tuile (03-systeme-visuel.md § 7). Exemples, pas la maison. */
const ETATS: [string, Presentation][] = [
  ['Arrêt', { classes: '', icone: 'lightbulb', nom: 'Salle de bain 2', etat: 'Éteinte' }],
  ['Marche', { classes: 'lampe marche', icone: 'lightbulb', nom: 'Chambre 1', etat: '82 % · 2 700 K' }],
  ['Marche, couleur réelle de la lampe', { classes: 'lampe marche', lueur: '150 184 255', icone: 'lightbulb', nom: 'Nanoleaf', etat: '30 % · blanc froid' }],
  ['Commande envoyée, pas encore confirmée', { classes: 'lampe marche demande', icone: 'lightbulb', nom: 'Chambre 1', etat: 'Allumage…' }],
  ['Sans confirmation de l’appareil', { classes: 'echec', icone: 'lightbulb', nom: 'Chambre 1', etat: 'Pas de réponse' }],
  ['Valeur périmée', { classes: 'perime', icone: 'lightbulb', nom: 'Salle de bain 3', etat: 'Éteinte, vue il y a 34 min', marque: 'clock-3' }],
  ['Jamais reçue', { classes: 'absent', icone: 'gauge', nom: 'Molette B3', etat: '—' }],
  ['Appareil injoignable', { classes: 'absent', icone: 'warehouse', nom: 'Garage', etat: 'Injoignable depuis le 15/07', marque: 'cloud-off' }],
  ['Protégé : ne se coupe pas d’ici', { classes: 'marche', icone: 'refrigerator', nom: 'Frigo 3', etat: '47 W · toujours alimenté', marque: 'lock' }],
  ['Manuel, avec fin connue', { classes: 'marche', couleur: '--m-chaud', icone: 'flame', nom: 'Shorai-31', etat: 'Jusqu’à 00:00', puce: { texte: 'Manuel', icone: 'hand' } }],
  ['Valeur calculée', { classes: '', icone: 'gauge', nom: 'Budget extérieur', etat: '519 W', puce: { texte: 'Calcul', qualite: 'estimee' } }],
  ['Valeur prévue', { classes: '', icone: 'sun', nom: 'Demain', etat: '19 kWh', puce: { texte: 'Prévu', qualite: 'prevue' } }],
  ['En alarme', { classes: 'marche', couleur: '--s-alarme-haute', icone: 'triangle-alert', nom: 'Congélateur P3', etat: 'Aucun courant depuis 47 min' }],
];

/** Deux points réels : prouve que le flux arrive jusqu'à l'écran. */
function EnDirect() {
  const lampe = useObjet('matter:2'), on = usePoint('matter:2/on'), maison = usePoint('energie:bilan/maison_w');
  return (
    <div className="etats">
      <TuileVue p={{ classes: on?.v ? 'lampe marche' : '', icone: 'lightbulb', nom: lampe?.court ?? '—', etat: on ? (on.v ? 'Allumée' : 'Éteinte') : '—' }} />
      <TuileVue p={{ classes: 'marche', couleur: '--m-maison', icone: 'zap', nom: 'Maison', etat: puissance(typeof maison?.v === 'number' ? maison.v : null) }} />
    </div>
  );
}

export default function Composants() {
  return (
    <>
      <Entete titre="Composants" phrase="Chaque appareil est dans l’un de ces états. Aucun ne dépend de la couleur seule." />
      <div className="pile">
        <Carte titre="En direct" plate><EnDirect /></Carte>
        <Carte titre="Tuiles commandables" plate><div className="tuiles trois">{['matter:2', 'matter:26', 'matter:8'].map((o) => <Tuile key={o} objet={o} taille="large" />)}</div></Carte>
        <Carte titre="États d’une tuile" plate>
          <div className="etats" style={{ gap: '18px 16px' }}>
            {ETATS.map(([t, p]) => <div key={t} className="col" style={{ gap: 8 }}><span className="petit att">{t}</span><TuileVue p={p} /></div>)}
          </div>
        </Carte>
      </div>
    </>
  );
}
