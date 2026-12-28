import { useMemo } from 'react';
import { Segments, useChoix } from '../../composants/Segments';
import { Silhouette } from '../../composants/Silhouette';
import { Vide } from '../../composants/Vide';
import { useHistorique } from '../../crochets';
import { Courbe, Courbes } from '../../dessins/Courbe';
import { moments } from '../../dessins/moments';
import { nombre, pourcent, temperature } from '../../format';
import type { Nombre } from '../../types';

export const DUREES = [['24', '24 h'], ['72', '3 j'], ['168', '7 j']] as const;
const degres = (v: number) => `${nombre(v, v % 1 ? 1 : 0)}°`, humide = (v: number) => `${v} %`;

/** Température d'une pièce : heures de marche du climatiseur en fond, seuils de la règle en repères, humidité dessous. */
export function CourbePiece({ point, humidite, clim, bas, haut, titre = 'Historique' }: { point: string; humidite?: string; clim?: string; bas?: Nombre; haut?: Nombre; titre?: string | null }) {
  const [duree, setDuree] = useChoix('maison.temperature', DUREES), heures = Number(duree), { donnees: d, erreur } = useHistorique(clim ? [point, `${clim}/power`] : [point], heures);
  const traces = useMemo(() => [{ nom: 'Température', couleur: '--m-chaud', valeurs: (d?.series.find((s) => s.point === point)?.valeurs ?? []) as [number, Nombre][] }], [d, point]);
  const fond = useMemo(() => {
    const l = moments((d?.series.find((s) => s.point === `${clim}/power`)?.valeurs ?? []) as [number, unknown][], d?.debut ?? 0, Math.min(d?.fin ?? 0, Date.now())), long = l.reduce((m, [a, b]) => Math.max(m, b - a), 0);
    let nomme = false;
    // Un seul mot, sur la plus longue : les autres se lisent pareil.
    return l.map(([de, a]) => { const dit = !nomme && a - de === long && long > (heures * 3600000) / 10; if (dit) nomme = true; return { de, a, nom: dit ? 'en marche' : '' }; });
  }, [d, clim, heures]);
  const reperes = useMemo(() => [typeof bas === 'number' ? { v: bas, nom: `relance sous ${degres(bas)}` } : null, typeof haut === 'number' ? { v: haut, nom: `arrêt à ${degres(haut)}` } : null].filter((x) => x !== null), [bas, haut]);
  const vide = d && !traces[0].valeurs.some((v) => v[1] !== null), hygro = useMemo(() => (humidite ? [{ point: humidite, nom: 'Humidité', couleur: '--m-frais' }] : []), [humidite]);
  const choix = <Segments classe="pousse" libelle="Durée des courbes" valeurs={DUREES} actif={duree} surChoix={setDuree} />;
  return (
    <section>
      <div className="titre">{titre && <h2>{titre}</h2>}{choix}</div>
      {!d ? (erreur ? <Vide icone="cloud-off" texte={erreur} /> : <Silhouette hauteur={206} />) : vide ? <Vide texte="Pas de courbe sur cette période." /> : <Courbes traces={traces} libelle="Température de la pièce" de={d.debut} a={d.fin} format={temperature} axeY={degres} libre fond={fond} reperes={reperes} />}
      {humidite && <><div className="petit att" style={{ marginTop: 10 }}>Humidité</div><Courbe points={hygro} heures={heures} libelle="Humidité de la pièce" format={pourcent} axeY={humide} libre hauteur={120} /></>}
    </section>
  );
}
