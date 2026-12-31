import { EtatEau } from '../../composants/CarteEau';
import { Icone } from '../../composants/Icone';
import { Pourquoi } from '../../composants/Pourquoi';
import { Segments, useChoix } from '../../composants/Segments';
import { Courbe } from '../../dessins/Courbe';
import { consigne } from '../../format';
import type { Objet } from '../../types';
import { useActives, useCommande, useSujet } from '../../crochets';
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
      <Mode joignable={joignable} />
      <section>
        <div className="titre"><h2>Température de la cuve</h2><Segments classe="pousse" libelle="Durée des courbes" valeurs={DUREES} actif={duree} surChoix={setDuree} /></div>
        <Courbe points={[{ point: `${o.id}/temp_c`, nom: 'Eau', couleur: '--m-chaud' }, { point: `${o.id}/cible_c`, nom: 'Cible', couleur: '--m-frais' }]} heures={Number(duree)} libelle="Température de la cuve" format={consigne} axeY={degres} libre />
      </section>
      <Automatismes objet={o.id} />
    </>
  );
}

const MODES = [['HEAT_PUMP', 'Pompe à chaleur', 'thermometer'], ['TURBO', 'Turbo', 'flame'], ['VACATION', 'Veille', 'moon']] as const;
/** Mode choisi à la main. Le programme décide de nouveau toutes les cinq minutes : l'écran le dit. */
function Mode({ joignable }: { joignable: boolean }) {
  const e = useSujet('eau'), actives = useActives(), [c, envoyer] = useCommande('lg:chauffe-eau', 'mode'), fige = !joignable || actives !== 'oui' || c.etape === 'demande', mode = c.etape === 'demande' ? c.voulu : e?.mode;
  return (
    <Partie titre="Mode">
      <div className="col" style={{ gap: 10 }}>
        <div className="modes" role="group" aria-label="Mode du chauffe-eau">{MODES.map(([m, nom, icone]) => <button key={m} aria-pressed={mode === m} disabled={fige} onClick={() => envoyer(m)}><Icone nom={icone} />{nom}</button>)}</div>
        <Echec objet="lg:chauffe-eau" cles={['mode']} /><Empeche joignable={joignable} actives={actives} />
        <p className="petit att" style={{ margin: 0 }}>Un mode choisi ici tient jusqu’à la prochaine décision du programme, cinq minutes au plus. Pour un changement durable, modifiez ses réglages.</p>
      </div>
    </Partie>
  );
}
