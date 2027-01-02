import { Carte } from '../../composants/Carte';
import { Icone } from '../../composants/Icone';
import { useMaintenant } from '../../crochets';
import { age } from '../../format';
import type { AppareilSuivi } from '../../types';
import { apprentissage, majuscule, minuscule } from './calculs';

/** Pannes lentes : chaque appareil comparé à lui-même, chaque nuit (ecrans/11-systeme.md § 5). */
export function Appareils({ liste }: { liste: AppareilSuivi[] }) {
  const maintenant = useMaintenant(60000), derivent = liste.filter((x) => x.etat === 'derive'), vus = liste.filter((x) => x.etat === 'normal' || x.etat === 'muet'), neufs = liste.filter((x) => x.etat === 'apprend');
  return (
    <Carte titre="Santé des appareils" ordre={4}>
      <div className="petit att">{derivent.length ? 'Comparés à leur habitude, chaque nuit.' : `Aucun ne s’écarte de son habitude${vus.length ? '' : ' : ils sont encore en apprentissage'}.`}</div>
      <div className="liste">
        {derivent.map((x) => (
          <div key={x.id} className="col" style={{ gap: 4, padding: '12px 0', borderBottom: '1px solid var(--s-bordure)' }}>
            <div className="ligne"><Icone nom="triangle-alert" /><span className="fort">{x.nom}</span><span className="petit att tab pousse">{age(x.depuis_ts, maintenant)}</span></div>
            <div>{majuscule(x.constat ?? '')}.</div>
            <div className="petit att">Cause probable : {minuscule(x.cause ?? '')}</div>
            <div className="petit"><span className="fort">À faire : </span>{minuscule(x.action ?? '')}</div>
            {x.mesure && x.habitude && <div className="petit att tab">Mesuré : {x.mesure} ; d’habitude : {x.habitude}</div>}
          </div>
        ))}
        {vus.map((x) => <div key={x.id} className="rang paire"><span className="fort">{x.nom}</span><span className="petit att tab droite">{x.etat === 'muet' ? 'Plus de mesures' : x.mesure}</span></div>)}
      </div>
      {neufs.length > 0 && <details className="repli"><summary>{apprentissage(neufs)}<Icone nom="chevron-right" /></summary><div className="liste">{neufs.map((x) => <div key={x.id} className="rang paire"><span>{x.nom}</span><span className="att tab droite">{x.jours} jours sur {x.faut}</span></div>)}</div></details>}
    </Carte>
  );
}
