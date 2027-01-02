import { EtatEau } from '../../composants/CarteEau';
import { Icone } from '../../composants/Icone';
import { Pourquoi } from '../../composants/Pourquoi';
import { Segments, useChoix } from '../../composants/Segments';
import { Courbe } from '../../dessins/Courbe';
import { consigne, heure } from '../../format';
import type { Objet } from '../../types';
import { useActives, useCommande, useMaintenant, useSujet } from '../../crochets';
import { Automatismes, Echec, Partie } from './Communs';
import { Empeche } from './Lampe';
import { DUREES } from './Temperature';

const degres = (v: number) => `${v}°`;
/** Chauffe-eau : son état, puis la température de la cuve et celle qui est visée. */
export function Eau({ o, joignable }: { o: Objet; joignable: boolean }) {
  const [duree, setDuree] = useChoix('maison.temperature', DUREES);
  return (
    <>
      <EtatEau />
      <Pourquoi o={o} />
      <Manuel joignable={joignable} />
      <section>
        <div className="titre"><h2>Température de la cuve</h2><Segments classe="pousse" libelle="Durée des courbes" valeurs={DUREES} actif={duree} surChoix={setDuree} /></div>
        <Courbe points={[{ point: `${o.id}/temp_c`, nom: 'Eau', couleur: '--m-chaud' }, { point: `${o.id}/cible_c`, nom: 'Cible', couleur: '--m-frais' }]} heures={Number(duree)} libelle="Température de la cuve" format={consigne} axeY={degres} libre />
      </section>
      <Automatismes objet={o.id} />
    </>
  );
}

const MODES = [['HEAT_PUMP', 'Pompe à chaleur', 'thermometer'], ['TURBO', 'Turbo', 'flame'], ['VACATION', 'Arrêt', 'power']] as const;
const POUR = [['1', '1 h'], ['2', '2 h'], ['4', '4 h'], ['8', '8 h'], ['12', '12 h']] as const;
/** Mode choisi à la main pour une durée : il passe devant toute la logique, puis elle reprend seule. */
function Manuel({ joignable }: { joignable: boolean }) {
  const e = useSujet('eau'), actives = useActives(), [c, envoyer] = useCommande('lg:chauffe-eau', 'manuel'), [pour, setPour] = useChoix('maison.eau.duree', POUR), maintenant = useMaintenant(60000);
  const fige = !joignable || actives !== 'oui' || c.etape === 'demande', m = e?.manuel ?? null, mode = c.etape === 'demande' ? (c.voulu as { mode: string }).mode : m?.mode;
  return (
    <Partie titre="Mode manuel">
      <div className="col" style={{ gap: 10 }}>
        <Segments libelle="Durée du mode manuel" valeurs={POUR} actif={pour} surChoix={setPour} />
        <div className="modes" role="group" aria-label="Mode du chauffe-eau">{MODES.map(([x, nom, icone]) => <button key={x} aria-pressed={mode === x} disabled={fige} onClick={() => envoyer({ mode: x, duree_h: Number(pour) })}><Icone nom={icone} />{nom}</button>)}</div>
        {m && <div className="actions" style={{ marginTop: 0, alignItems: 'center' }}><span className="fort">{MODES.find(([x]) => x === m.mode)?.[1]} jusqu’à {heure(m.jusqua_ts, maintenant)}</span><button className="btn" disabled={fige} onClick={() => envoyer({ mode: 'AUTO' })}>Revenir à l’automatique</button></div>}
        <Echec objet="lg:chauffe-eau" cles={['manuel']} /><Empeche joignable={joignable} actives={actives} />
        <p className="petit att" style={{ margin: 0 }}>Choisissez la durée, puis le mode : il part aussitôt et passe devant les réglages, le plan et le soleil. Ensuite, l’automatique reprend seul. Une chauffe s’arrête avant si la batterie passe sous le minimum de la chauffe garantie.</p>
      </div>
    </Partie>
  );
}
