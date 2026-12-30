import { useEffect, type ReactNode } from 'react';
import { Carte } from '../../composants/Carte';
import { CarteClim } from '../../composants/CarteClim';
import { CarteEau } from '../../composants/CarteEau';
import { Entete } from '../../composants/Entete';
import { Onglets } from '../../composants/Onglets';
import { Tuile } from '../../composants/Tuile';
import { commandes, useActives, useMaintenant, useSujet, useValeurs } from '../../crochets';
import { pourcent, temperature } from '../../format';
import type { Piece, Registre, Zone } from '../../types';
import { CamerasDe } from '../cameras/Cameras';
import { RadarsDe, useRadarsDe } from '../presence/RadarDe';
import { CourbePiece } from '../appareil/Temperature';
import { pilotee } from '../lumieres/calculs';
import { composer, nomIci, phrasePiece, seuils, voisines, type CarteDe } from './calculs';
import { BudgetClim, ResumeBatteries, ResumeEnergie, Soleil } from './Resumes';

const TITRES: Partial<Record<CarteDe['genre'], string>> = { lumiere: 'Lumière', prises: 'Prises', musique: 'Musique', capteurs: 'Capteurs', autres: 'Mesures' };

export function UnePiece({ z, r, p }: { z: Zone; r: Registre; p: Piece | undefined }) {
  // Un radar a sa carte, avec le plan : sa tuile ne répéterait que « Quelqu'un ».
  const radars = useRadarsDe(z.id), l = composer(z.id, r).map((c) => (radars.length && c.genre === 'capteurs' ? { ...c, objets: c.objets.filter((o) => !o.id.startsWith('radar:')) } : c)).filter((c) => c.objets.length), clims = useSujet('clim'), automatismes = useSujet('automatismes'), actives = useActives(), maintenant = useMaintenant(60000);
  const lampes = l.find((c) => c.genre === 'lumiere')?.objets ?? [], lire = useValeurs(lampes.map((o) => `${o.id}/on`)), allumees = lampes.filter((o) => { const v = lire(`${o.id}/on`); return v?.d && v.v === true; });
  const unites = l.filter((c) => c.genre === 'clim').flatMap((c) => clims?.unites.find((u) => u.id === c.objets[0].id) ?? []), etage = r.etages.find((e) => e.id === z.etage), seule = new Set(l.map((c) => c.cote)).size === 1;
  useEffect(() => { document.title = `${z.court} · Maison`; }, [z.court]);

  const tuiles = (c: CarteDe) => {
    const lumiere = c.genre === 'lumiere', eteindre = lumiere && allumees.length >= 2 && actives !== 'non' && <button type="button" className="lien" disabled={actives === 'coupe'} onClick={() => allumees.forEach((o) => void commandes.envoyer(o.id, 'on', false))}>Tout éteindre</button>;
    return <Carte key={c.genre} plate titre={TITRES[c.genre]} ordre={c.ordre} plus={eteindre && <span className="pousse">{eteindre}</span>}><div className={seule ? 'tuiles trois' : lumiere || c.objets.length === 1 ? 'tuiles une' : 'tuiles deux'}>{c.objets.map((o) => <Tuile key={o.id} objet={o.id} nom={nomIci(o, z)} taille={lumiere ? 'large' : undefined} automatique={lumiere && pilotee(o.id, automatismes)} />)}</div></Carte>;
  };
  const rendre = (c: CarteDe): ReactNode => {
    const o = c.objets[0], [bas, haut] = seuils(unites[0]);
    switch (c.genre) {
      case 'clim': return <CarteClim key={o.id} objet={o.id} titre="Climatisation" sous={o.court} ordre={c.ordre} />;
      case 'eau': return <CarteEau key="eau" ordre={c.ordre} />;
      case 'temperature': { const a = (k: string) => o.points.some((x) => x.cle === k); return <Carte key="temperature" ordre={c.ordre}><CourbePiece titre="Température" point={`${o.id}/temperature_c`} humidite={a('humidity_pct') ? `${o.id}/humidity_pct` : undefined} clim={unites[0]?.id} bas={bas} haut={haut} /></Carte>; }
      case 'batteries': return <ResumeBatteries key="batteries" ordre={c.ordre} />;
      case 'energie': return <ResumeEnergie key="energie" ordre={c.ordre} />;
      case 'soleil': return <Soleil key="soleil" objet={o} ordre={c.ordre} />;
      case 'exterieure': return <BudgetClim key="exterieure" ordre={c.ordre} />;
      default: return tuiles(c);
    }
  };
  const cote = (x: CarteDe['cote']) => l.filter((c) => c.cote === x).map(rendre), liens = voisines(r, z);
  return (
    <>
      <Entete surtitre={etage?.nom ?? 'Dehors'} titre={z.nom} phrase={p && phrasePiece({ ...p, vide: !l.length && !radars.length }, unites, allumees.length, maintenant)}
        droite={p?.temperature_c != null && <div className="dehors"><b className="tab">{temperature(p.temperature_c)}</b><div className="petit att tab">{p.humidite_pct === null ? (p.q === 'estimee' ? 'sonde de l’unité' : '') : `${pourcent(p.humidite_pct)} d’humidité`}</div></div>} />
      {liens.length > 1 && <Onglets liste={liens.map((x) => [`/pieces/${x.id}`, x.nom] as const)} actif={`/pieces/${z.id}`} libelle={`Pièces, ${etage?.nom ?? 'dehors'}`} />}
      {seule ? <div className="pile rangee"><CamerasDe lieu={z.id} ordre={0} /><RadarsDe l={radars} ordre={3} />{l.map(rendre)}</div> : <div className="grille fusion"><div className="g-7 pile"><CamerasDe lieu={z.id} ordre={0} />{cote('gauche')}</div><div className="g-5 pile">{cote('droite')}<RadarsDe l={radars} ordre={6} /></div></div>}
    </>
  );
}
