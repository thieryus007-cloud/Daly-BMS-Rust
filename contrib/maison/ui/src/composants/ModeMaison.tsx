import { useActives, useCommande, useMaintenant, usePoints } from '../crochets';
import { age } from '../format';
import { Carte } from './Carte';
import { Choisir } from './Choisir';
import { Icone } from './Icone';

const OBJET = 'maison:mode', MODES = [['present', 'Présent'], ['absent', 'Absent'], ['nuit', 'Nuit'], ['vacances', 'Vacances']] as const;
/** Ce que le mode entraîne, réglé dans Automatismes (« Mode de la maison »). */
const DIT: Record<string, string> = { present: 'La maison suit ses réglages habituels.', absent: 'Lampes et musique éteintes, chauffage réduit, mouvements signalés.', nuit: 'Toutes les lampes éteintes.', vacances: 'Lampes et musique éteintes, chauffage au minimum, mouvements signalés.' };

/** Mode de la maison ; rien tant qu'aucun service ne le publie. */
export function ModeMaison({ classe, ordre }: { classe?: string; ordre?: number }) {
  const lire = usePoints(OBJET, ['mode', 'depuis_ts', 'par']), [c, envoyer] = useCommande(OBJET, 'mode'), fige = useActives() !== 'oui', maintenant = useMaintenant(60000);
  const mode = lire('mode')?.v, depuis = lire('depuis_ts')?.v, par = lire('par')?.v;
  if (typeof mode !== 'string') return null;
  const actif = c.etape === 'demande' ? String(c.voulu) : mode;
  return (
    <Carte classe={classe} titre="Mode de la maison" ordre={ordre}>
      <div className="col" style={{ gap: 10 }}>
        <Choisir nom="Mode de la maison" valeurs={MODES} actif={actif} desactive={fige || c.etape === 'demande'} surChoix={(v) => { if (v !== mode) envoyer(v); }} />
        <div className="petit">{DIT[actif]}</div>
        {typeof depuis === 'number' && <div className="petit att">{age(depuis * 1000, maintenant)}{typeof par === 'string' && par ? ` · ${par}` : ''}</div>}
        {c.etape === 'echec' && <div className="echec-ligne" role="alert"><Icone nom="triangle-alert" /><span>{c.message}</span><button className="btn" onClick={() => envoyer(c.voulu)}>Réessayer</button></div>}
      </div>
    </Carte>
  );
}
