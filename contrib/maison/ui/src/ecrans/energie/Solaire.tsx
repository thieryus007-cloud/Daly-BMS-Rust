import { useMemo, type CSSProperties } from 'react';
import { Carte } from '../../composants/Carte';
import { Jauge } from '../../composants/Chiffre';
import { Feuille } from '../../composants/Feuille';
import { Icone } from '../../composants/Icone';
import { Silhouette } from '../../composants/Silhouette';
import { Vide } from '../../composants/Vide';
import { useHistorique, useMaintenant, useSujet } from '../../crochets';
import { Courbe, Courbes, type Trace } from '../../dessins/Courbe';
import { plafond } from '../../dessins/echelles';
import { Etincelle } from '../../dessins/Etincelle';
import { courant, energie as kwh, irradiance, joindre, minuit, nombre, puissance, puissancePaire, tensionPack } from '../../format';
import { Lien, remplacer, useRoute } from '../../routes';
import type { Chargeur, Nombre, Reseaux, Ruban, Solaire as Donnees } from '../../types';
import { Paires } from '../../composants/Listes';

const NOMBRES = ['', 'Un chargeur se retient', 'Deux chargeurs se retiennent', 'Trois chargeurs se retiennent', 'Quatre chargeurs se retiennent', 'Cinq chargeurs se retiennent'];
const kw = (v: number) => `${nombre(v / 1000, v % 1000 ? 1 : 0)} kW`;

export default function Solaire() {
  const s = useSujet('solaire'), ruban = useSujet('ruban'), micro = useSujet('reseaux')?.micro, maintenant = useMaintenant(60000), { parametres } = useRoute();
  const ids = s?.chargeurs.map((c) => c.id).join(',') ?? '', h = useHistorique(useMemo(() => (ids ? ids.split(',').map((n) => `champ:${n}/power_w`) : []), [ids]), 24, 300);
  if (!s) return <Silhouette hauteur={420} />;
  const ouvert = s.chargeurs.find((c) => String(c.id) === parametres.get('champ'));
  return (
    <div className="grille">
      <Carte classe="g-8" titre="Le soleil">
        {(s.bridees ?? 0) >= 1 && <div className="bandeau-info"><Icone nom="sun" /><span>{NOMBRES[s.bridees!] ?? `${s.bridees} chargeurs se retiennent`} : la batterie est presque pleine. C’est le moment d’utiliser de l’énergie.</span></div>}
        <div className="col" style={{ '--c': 'var(--m-solaire)', gap: 2 } as CSSProperties}>
          <span className="geant tab">{joindre(puissancePaire(s.total_w))}</span>
          <span className="att">{kwh(s.jour_kwh)}{s.prevu_kwh === null ? ' aujourd’hui' : ` sur ${nombre(s.prevu_kwh, s.prevu_kwh >= 10 ? 0 : 1)} prévus`}</span>
          {s.prevu_kwh !== null && s.jour_kwh !== null && <Jauge libelle="Soleil reçu sur le soleil prévu, en kWh" valeur={s.jour_kwh} max={s.prevu_kwh} />}
        </div>
        <div style={{ marginTop: 16 }}>{ruban ? <Journee r={ruban} maintenant={maintenant} /> : <Silhouette hauteur={260} />}</div>
      </Carte>
      <Carte classe="g-4" titre="Demain">
        {s.demain ? <div className="col"><div><span className="grand tab">{nombre(s.demain.kwh)}</span> <span className="att">kWh</span></div><div className="att">entre {nombre(s.demain.bas_kwh)} et {nombre(s.demain.haut_kwh)} kWh selon les nuages</div></div> : <Vide texte="Prévision indisponible." />}
        <div style={{ marginTop: 14 }}><Paires liste={[['Ensoleillement maintenant', irradiance(s.irradiance_wm2)], ['Panneaux, par les chargeurs', puissance(s.mppt_w)], ['Micro-onduleurs', puissance(s.micro_w)]]} /></div>
      </Carte>
      {s.chargeurs.map((c) => <Champ key={c.id} c={c} valeurs={(h.donnees?.series.find((x) => x.point === `champ:${c.id}/power_w`)?.valeurs ?? []) as [number, Nombre][]} maintenant={maintenant} />)}
      <MicroOnduleurs s={s} micro={micro} />
      {ouvert && <FeuilleChamp c={ouvert} />}
    </div>
  );
}

/** De minuit à minuit : produit et prévu la veille, puis prévu. */
function Journee({ r, maintenant }: { r: Ruban; maintenant: number }) {
  const a = minuit(maintenant), b = minuit(maintenant, 1);
  const traces = useMemo<Trace[]>(() => {
    const lire = (v: Nombre[], ts = r.passe.ts) => ts.map((t, i): [number, Nombre] => [t - 450000, v[i] ?? null]).filter(([t]) => t >= a && t < b);
    const prevu = lire(r.passe.soleil_prevu_w), suite = lire(r.futur.soleil_w, r.futur.ts);
    return [{ nom: 'Produit', couleur: '--m-solaire', aire: true, valeurs: lire(r.passe.soleil_w) }, ...(prevu.some((x) => x[1] !== null) ? [{ nom: 'Prévu la veille', couleur: '--s-proc-normal', pointille: true, valeurs: prevu }] : []), ...(suite.length ? [{ nom: 'Prévu', couleur: '--m-solaire', pointille: true, valeurs: suite }] : [])];
  }, [r, a, b]);
  return <Courbes traces={traces} de={a} a={b} hauteur={260} max={plafond(traces.flatMap((x) => x.valeurs.map((v) => v[1])), 1000)} format={puissance} axeY={kw} libelle="Soleil produit et prévu aujourd’hui" />;
}

/** Rose des vents réduite à un trait : le haut est le nord. */
function Boussole({ azimut }: { azimut: number }) {
  return <svg className="boussole" width="28" height="28" viewBox="-14 -14 28 28" role="img" aria-label={`Orientation ${azimut}°`}><circle r="12.5" fill="none" stroke="var(--s-bordure)" strokeWidth="1.5" /><g transform={`rotate(${azimut})`}><path d="M0 2L0 -9" stroke="var(--m-solaire)" strokeWidth="3" strokeLinecap="round" /></g><circle r="2" fill="var(--s-texte-attenue)" /></svg>;
}

function Champ({ c, valeurs, maintenant }: { c: Chargeur; valeurs: [number, Nombre][]; maintenant: number }) {
  return (
    <Carte classe="g-4" titre={c.nom} plus={<span className="pousse">{c.azimut !== null && <Boussole azimut={c.azimut} />}</span>}>
      <Lien className="col champ" vers={`/energie/solaire?champ=${c.id}`} aria-label={`${c.nom}, ${puissance(c.puissance_w)}, voir le détail`} style={{ '--c': 'var(--m-solaire)' } as CSSProperties}>
        <span className="ligne" style={{ alignItems: 'baseline' }}><span className="grand tab">{joindre(puissancePaire(c.puissance_w))}</span><span className="petit att pousse">{c.q === 'perimee' ? 'Ne répond plus' : c.etat}</span></span>
        <Jauge classe="large" libelle={`Puissance sur ${puissance(c.crete_w)} de crête`} valeur={c.puissance_w ?? 0} max={c.crete_w} />
        <span className="petit att tab">{kwh(c.jour_kwh)} aujourd’hui · au plus {puissance(c.max_jour_w)}</span>
        <Etincelle valeurs={valeurs} max={Math.max(200, ...valeurs.map((v) => v[1] ?? 0))} couleur="--m-solaire" maintenant={maintenant} libelle={`${c.nom} depuis minuit, au plus ${puissance(c.max_jour_w)}`} />
      </Lien>
    </Carte>
  );
}

function FeuilleChamp({ c }: { c: Chargeur }) {
  const points = useMemo(() => [{ point: `champ:${c.id}/power_w`, nom: 'Puissance', couleur: '--m-solaire', aire: true }], [c.id]);
  return (
    <Feuille surtitre="Panneaux solaires" titre={c.nom} surFermeture={() => remplacer('/energie/solaire')}>
      <Paires liste={[['Maintenant', puissance(c.puissance_w)], ['Aujourd’hui', kwh(c.jour_kwh)], ['Au plus aujourd’hui', puissance(c.max_jour_w)], ['Crête', puissance(c.crete_w)], ['Orientation, pente', `${nombre(c.azimut)}° · ${nombre(c.inclinaison)}°`]]} />
      <div><h2>Les dernières 24 heures</h2><Courbe points={points} heures={24} libelle={`Puissance du champ ${c.nom}`} format={puissance} axeY={kw} /></div>
      <details><summary>Détails techniques</summary><Paires liste={[['Chargeur', `n° ${c.id}`], ['État', c.etat], ['Tension des panneaux', tensionPack(c.tension_v)], ['Courant vers la batterie', courant(c.courant_a)]]} /></details>
    </Feuille>
  );
}

function MicroOnduleurs({ s, micro }: { s: Donnees; micro: Reseaux['micro'] | undefined }) {
  const etat = !micro || micro.en_service === null ? 'État inconnu' : micro.en_service ? 'En service' : micro.coupee_par === 'fréquence' ? `Coupés : fréquence trop haute (${nombre(micro.frequence_hz, 1)} Hz)` : `Coupés : ${micro.coupee_par ?? 'cause inconnue'}`;
  return (
    <Carte classe="g-4" titre="Micro-onduleurs">
      <div className="ligne" style={{ alignItems: 'baseline' }}><span className="grand tab">{joindre(puissancePaire(s.micro_w))}</span><span className="petit att pousse">{etat}</span></div>
      {micro && <Paires liste={micro.canaux.map((c) => [c.nom, c.ferme === false ? 'Coupé' : puissance(c.puissance_w)] as const)} />}
      {micro?.seuil_hz != null && <div className="petit att">Ils se coupent d’eux-mêmes au-dessus de {nombre(micro.seuil_hz, 1)} Hz, quand la batterie est pleine.</div>}
    </Carte>
  );
}
