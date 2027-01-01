import { useMemo, type CSSProperties } from 'react';
import { Carte } from '../../composants/Carte';
import { Jauge } from '../../composants/Chiffre';
import { Icone } from '../../composants/Icone';
import { Silhouette } from '../../composants/Silhouette';
import { Vide } from '../../composants/Vide';
import { useMaintenant, usePoint, useSujet } from '../../crochets';
import { cleJour } from '../../dates';
import { Barres } from '../../dessins/BarresJour';
import { Empile } from '../../dessins/Empile';
import { energie as kwh, minuit, nombre, pourcent, puissance, tensionPack } from '../../format';
import { useJours } from '../../lecture';
import { aller } from '../../routes';
import type { Energie, Nombre, Onduleur, Reseaux } from '../../types';
import { couleurUsage, PRISES_AUTRES, PRISES_ELECTRO, PRISES_FROID, USAGES } from '../../usages';
import { ranger } from './calculs';

const PRISES = [...PRISES_ELECTRO, ...PRISES_FROID, ...PRISES_AUTRES];
interface Appareil { point: string; objet: string; nom: string; lieu: string; jour: Nombre; hier: Nombre; couleur: string }

export default function Usages() {
  const e = useSujet('synthese')!.energie, registre = useSujet('registre'), reseaux = useSujet('reseaux'), maintenant = useMaintenant(60000), auj = cleJour(maintenant);
  const cles = useMemo(() => Array.from({ length: 7 }, (_, i) => cleJour(minuit(maintenant, i - 7))), [auj]), lu = useJours(cles[0], auj), jours = useMemo(() => ranger([...cles, auj], lu.donnees?.jours ?? []), [lu.donnees, cles]);
  const [veille, jour] = [jours[6]?.valeurs, jours[7]?.valeurs], objet = (id: string) => registre?.objets.find((o) => o.id === id), lieu = (id: string) => registre?.zones.find((z) => z.id === objet(id)?.lieu)?.court ?? '';
  const appareils: Appareil[] = [
    { point: 'lg:chauffe-eau/power_w', objet: 'lg:chauffe-eau', nom: 'Eau chaude', lieu: lieu('lg:chauffe-eau'), jour: jour?.eau_kwh ?? null, hier: veille?.eau_kwh ?? null, couleur: '--m-eau' },
    { point: 'toshiba:budget/power_w', objet: 'toshiba:budget', nom: 'Climatisation', lieu: 'Trois unités', jour: jour?.clim_kwh ?? null, hier: veille?.clim_kwh ?? null, couleur: '--m-clim' },
    ...PRISES.map((n) => ({ point: `matter:${n}/power_w`, objet: `matter:${n}`, nom: objet(`matter:${n}`)?.court ?? `Prise ${n}`, lieu: lieu(`matter:${n}`), jour: jour?.[`obj:matter:${n}_kwh`] ?? null, hier: veille?.[`obj:matter:${n}_kwh`] ?? null, couleur: couleurUsage(`matter:${n}`) })),
  ].sort((a, b) => (b.jour ?? -1) - (a.jour ?? -1));
  const max = Math.max(0.1, ...appareils.map((a) => a.jour ?? 0)), talon = veille?.talon_w ?? null;
  return (
    <div className="grille">
      <Carte classe="g-5" titre="Les usages"><Liste e={e} /></Carte>
      <Carte classe="g-7" titre="Par appareil">
        <div className="liste">{appareils.map((a) => <Ligne key={a.objet} a={a} max={max} />)}</div>
        <div className="petit att" style={{ marginTop: 10 }}>Énergie depuis minuit, puis puissance maintenant.</div>
      </Carte>
      <Carte classe="g-5" titre="Consommation de fond">
        {!lu.donnees ? (lu.erreur ? <Vide icone="cloud-off" texte={lu.erreur} /> : <Silhouette hauteur={220} />) : talon === null ? <Vide texte="Connue après une journée complète de relevés." /> : <div style={{ marginBottom: 12 }}><span className="grand tab">{puissance(talon)}</span> <span className="att">en permanence hier, soit {kwh((talon * 24) / 1000)} par jour</span></div>}
        {lu.donnees && <Barres cles={cles} jours={jours.slice(0, 7)} aujourdhui={auj} cle="talon_w" couleur="--m-maison" mini={200} format={puissance} libelle="Consommation de fond" />}
      </Carte>
      <Carte classe="g-7" titre="Réseaux et départs">{reseaux ? <Departs r={reseaux} /> : <Silhouette hauteur={320} />}</Carte>
    </div>
  );
}

function Liste({ e }: { e: Energie }) {
  const l = USAGES.map((u) => ({ ...u, ...(e.usages.find((x) => x.id === u.id) ?? { w: null, jour_kwh: null }) })), total = e.maison_jour_kwh, tout = l.reduce((s, u) => s + (u.jour_kwh ?? 0), 0);
  return (
    <div className="col" style={{ gap: 12 }}>
      <div className="ligne" style={{ alignItems: 'baseline' }}><span className="grand tab">{puissance(e.maison_w)}</span><span className="att">maintenant · {kwh(total)} depuis minuit</span></div>
      <Empile libelle="Part de chaque usage depuis minuit" parts={l.map((u) => ({ cle: u.id, couleur: u.couleur, v: u.jour_kwh ?? 0 }))} />
      <div className="liste">
        {l.map((u) => (
          <div key={u.id} className="rang usage"><i className="cle" style={{ background: `var(${u.couleur})` }} /><span>{u.nom}</span><span className="tab att">{puissance(u.w)}</span><span className="tab fort">{kwh(u.jour_kwh)}</span><span className="tab att petit part">{u.jour_kwh !== null && tout ? pourcent((100 * u.jour_kwh) / tout) : ''}</span></div>
        ))}
      </div>
    </div>
  );
}

function Ligne({ a, max }: { a: Appareil; max: number }) {
  const p = usePoint(a.point), w = typeof p?.v === 'number' && p.d ? p.v : null;
  return (
    <button className="rang appareil" onClick={() => aller(`/energie/usages?appareil=${encodeURIComponent(a.objet)}`)}>
      <span className="col" style={{ gap: 0 }}><span className="fort coupe-txt">{a.nom}</span><span className="petit att coupe-txt">{p && !p.d ? 'Injoignable' : a.lieu}</span></span>
      <span className="barre" style={{ '--c': `var(${a.couleur})` } as CSSProperties}><Jauge libelle={`${a.nom}, depuis minuit`} valeur={a.jour ?? 0} max={max} /></span>
      <span className="tab fort droite">{kwh(a.jour)}</span><span className="tab att droite">{puissance(w)}</span>
    </button>
  );
}

/** Un départ ou un compteur : sa feuille donne ses mesures et, s'il en a une, sa commande. */
function Rang({ objet, nom, plus, valeur, muet }: { objet: string; nom: string; plus?: string; valeur: string; muet?: boolean }) {
  return <button className={muet ? 'rang paire muet' : 'rang paire'} onClick={() => aller(`/energie/usages?appareil=${encodeURIComponent(objet)}`)}><span>{nom}</span><span className="tab ligne">{plus && <span className="att petit">{plus}</span>}<span className="fort">{valeur}</span></span></button>;
}

function Departs({ r }: { r: Reseaux }) {
  const colonne = (titre: string, o: Onduleur, n: 1 | 2) => {
    const l = r.departs.filter((d) => d.reseau === n && !d.id.startsWith('reste:')).sort((x, y) => (y.puissance_w ?? -1) - (x.puissance_w ?? -1)), reste = r.departs.find((d) => d.id === `reste:${n}`);
    return (
      <div>
        <div className="ligne" style={{ alignItems: 'baseline' }}><span className="fort">{titre}</span><span className="petit att">{o.nom}</span><span className="pousse grand tab">{puissance(o.puissance_w)}</span></div>
        {o.defaut ? <div className="ligne defaut"><Icone nom="octagon-alert" />Défaut : {o.defaut}</div> : <div className="petit att tab">{tensionPack(o.tension_v)} · {nombre(o.frequence_hz, 1)} Hz · {o.q === 'perimee' ? 'ne répond plus' : o.etat}</div>}
        <div className="liste" style={{ marginTop: 8 }}>
          {l.map((d) => <Rang key={d.id} objet={d.id} nom={d.nom} plus={kwh(d.jour_kwh)} valeur={d.q !== 'mesuree' ? 'Ne répond plus' : d.ferme === false ? 'Coupé' : puissance(d.puissance_w)} muet={d.ferme === false} />)}
          {reste && <div className="rang paire att"><span>Non mesuré</span><span className="tab">{puissance(reste.puissance_w)}</span></div>}
        </div>
      </div>
    );
  };
  return (
    <>
      <div className="deux-colonnes">{colonne('AC-1', r.ac1, 1)}{colonne('AC-2', r.ac2, 2)}</div>
      <div className="deux-colonnes" style={{ marginTop: 22 }}>
        <div>
          <span className="fort">Compteurs</span>
          <div className="liste" style={{ marginTop: 4 }}>{r.compteurs.map((c) => <Rang key={c.id} objet={c.id} nom={c.nom} valeur={c.q === 'mesuree' ? puissance(c.puissance_w) : 'Ne répond plus'} />)}</div>
        </div>
        <div>
          <span className="fort">Micro-onduleurs</span>
          <div className="liste" style={{ marginTop: 4 }}>{r.micro.canaux.map((c) => <Rang key={c.nom} objet="shelly:1" nom={c.nom} valeur={c.ferme === false ? 'Coupé' : puissance(c.puissance_w)} muet={c.ferme === false} />)}</div>
        </div>
      </div>
      <div className="petit att" style={{ marginTop: 12 }}>
        {r.ats.defaut ? <span className="defaut">Commutateur en défaut : {r.ats.defaut}</span> : <>Commutateur · source : {r.ats.source ?? 'inconnue'}.</>} Les départs mesurent les mêmes watts, au tableau électrique : ils ne s’ajoutent pas aux appareils.
      </div>
    </>
  );
}
