import { Carte } from '../../composants/Carte';
import { Puce } from '../../composants/TuileVue';
import { energie, heure, nombre } from '../../format';
import type { Clim, PieceChauffee } from '../../types';
import { direEffet, direGain, direPresence } from './calculs';

/** Plan de chauffage des 24 heures à venir, pièce par pièce (ecrans/04-confort.md § 6). Une simulation : rien n'est commandé. */
export function PlanChauffage({ plan, nom, ordre }: { plan: NonNullable<Clim['chauffage']>; nom: (lieu: string) => string; ordre: number }) {
  return (
    <Carte classe="g-12" titre="Chauffer moins, aussi chaud" ordre={ordre} plus={<Puce texte="Simulation" qualite="estimee" />}>
      <div>Le chauffage prendrait {energie(plan.kwh)} par jour au lieu de {energie(plan.actuel_kwh)}, dont {energie(plan.batterie_kwh)} à la batterie au lieu de {energie(plan.batterie_actuelle_kwh)}.</div>
      <div className="chauffe-plan">{plan.pieces.map((p) => <Piece key={p.lieu} p={p} nom={nom(p.lieu)} />)}</div>
      <div className="petit att">Barres : chauffage heure par heure ; trait violet : heures où la pièce sert. Calcul refait tous les quarts d’heure avec le soleil prévu, rien n’est commandé. Chaque pièce est comptée pour une part égale de l’unité extérieure.</div>
    </Carte>
  );
}
function Piece({ p, nom }: { p: PieceChauffee; nom: string }) {
  const max = Math.max(...p.heures.map((h) => h[1]), 1), debut = p.heures[0][0], marches = p.heures.filter((h) => h[1] > 0).length;
  return (
    <div>
      <div className="ligne" style={{ alignItems: 'baseline' }}><span className="fort">{nom}</span><span className="petit tab pousse">{direGain(p)}</span></div>
      <div className="chauffe-heures" role="img" aria-label={`${nom}, 24 h à venir : chauffage en marche ${marches} h, ${nombre(max)} W au plus`}>
        {p.heures.map(([t, w, occupee]) => <i key={t} className={occupee ? 'occupee' : undefined}><b style={{ height: `${(100 * w) / max}%` }} /></i>)}
      </div>
      <div className="ligne petit att tab"><span>{heure(debut, debut)}</span><span className="pousse">{heure(p.heures[12][0], p.heures[12][0])}</span><span className="pousse">{heure(debut, debut)}</span></div>
      <div className="petit">{direPresence(p)}</div>
      {direEffet(p).map((x) => <div key={x} className="petit att">{x}</div>)}
    </div>
  );
}
