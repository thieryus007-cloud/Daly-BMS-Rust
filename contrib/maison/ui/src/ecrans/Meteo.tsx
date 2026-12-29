import { useMemo, type CSSProperties } from 'react';
import { Carte } from '../composants/Carte';
import { Entete } from '../composants/Entete';
import { Icone } from '../composants/Icone';
import { Paires } from '../composants/Listes';
import { Segments, useChoix } from '../composants/Segments';
import { Attente, Silhouette } from '../composants/Silhouette';
import { Vide } from '../composants/Vide';
import { useMaintenant, useSujet } from '../crochets';
import { cleJour, jourDe, jourLong } from '../dates';
import { Courbes } from '../dessins/Courbe';
import { ABSENT, age, energie, heure, hhmm, joindre, minuit, nombre, pourcent, temperature } from '../format';
import type { Meteo as Document, MeteoJour, Nombre, Plan } from '../types';
import { direction, iconeCiel, MANQUE, nomCiel, place, uvEnMots } from './meteo/calculs';

const H = 3600000;
const degre = (v: Nombre) => (v === null ? ABSENT : `${nombre(v)}°`), kmh = (v: Nombre) => joindre([nombre(v), v === null ? '' : 'km/h']), mm = (v: Nombre) => joindre([nombre(v, 1), v === null ? '' : 'mm']);

/** `/meteo` : quel temps fait-il, et que faut-il prévoir (docs/dashboards/ecrans/14-meteo.md). */
export default function Meteo() {
  const m = useSujet('meteo'), plan = useSujet('plan'), prevu = useSujet('synthese')?.energie.soleil_prevu_kwh, maintenant = useMaintenant(30000);
  if (!m) return <><Entete titre="Météo" phrase={<Attente />} /><Silhouette hauteur={420} /></>;
  const n = m.maintenant, manque = MANQUE[m.etat];
  if (!n) return <><Entete titre="Météo" /><Carte><Vide icone="cloud-off" texte={manque ?? 'Pas de météo.'} /></Carte></>;
  const vieux = m.q === 'perimee';
  return (
    <>
      <Entete titre="Météo" phrase={vieux ? `${manque ?? 'La météo ne se renouvelle plus.'} Dernière réponse à ${heure(m.ts, maintenant)}.` : m.phrase} />
      <div className={vieux ? 'grille meteo perime' : 'grille meteo'}>
        {m.alertes.map((a, i) => (
          <Carte key={i} classe="g-12" ton="var(--s-alarme-haute)" titre={<span className="ligne"><Icone nom="triangle-alert" />{a.titre}</span>} ordre={0}>
            <p className="petit att" style={{ margin: 0 }}>{`${a.emetteur ? `${a.emetteur} · ` : ''}de ${heure(a.debut_ts, maintenant)} à ${heure(a.fin_ts, maintenant)}`}</p>{a.texte && <p className="texte-alerte">{a.texte}</p>}
          </Carte>
        ))}
        <Maintenant n={n} ts={m.ts} ordre={1} />
        <div className="g-8 pile">
          <Heures m={m} maintenant={maintenant} />
          {m.jours.length > 0 && <Carte titre={`${m.jours.length} jours à venir`} ordre={3}><div className="liste">{m.jours.map((j) => <Jour key={j.jour} j={j} jours={m.jours} soleil={soleilDe(j.jour, maintenant, prevu, plan)} maintenant={maintenant} />)}</div></Carte>}
        </div>
      </div>
    </>
  );
}

function Maintenant({ n, ts, ordre }: { n: NonNullable<Document['maintenant']>; ts: Document['ts']; ordre: number }) {
  const maintenant = useMaintenant(30000), d = direction(n.vent_deg), uv = uvEnMots(n.uv);
  return (
    <Carte classe="g-4" titre="Maintenant" ordre={ordre}>
      <div className="ciel"><Icone nom={iconeCiel(n.ciel, n.nuit)} /><div><div className="geant tab">{temperature(n.temperature_c)}</div><div className="fort">{n.texte || nomCiel(n.ciel)}</div><div className="petit att tab">Ressenti {temperature(n.ressenti_c)}</div></div></div>
      <Paires liste={[
        ['Vent', d ? `${kmh(n.vent_kmh)}, ${d}` : kmh(n.vent_kmh)], n.rafale_kmh === null ? null : ['Rafales', kmh(n.rafale_kmh)], n.pluie_mm_h ? ['Pluie', `${mm(n.pluie_mm_h)} en 1 h`] : null,
        ['Humidité', pourcent(n.humidite_pct)], n.rosee_c === null ? null : ['Point de rosée', temperature(n.rosee_c)], ['Pression', joindre([nombre(n.pression_hpa), 'hPa'])], ['Nuages', pourcent(n.nuages_pct)],
        uv ? ['Indice UV', `${nombre(n.uv, 1)}, ${uv}`] : null, n.visibilite_m === null ? null : ['Visibilité', n.visibilite_m >= 10000 ? '10 km ou plus' : joindre([nombre(n.visibilite_m / 1000, 1), 'km'])],
        n.lever_ts && n.coucher_ts ? ['Soleil', `${hhmm(n.lever_ts)} – ${hhmm(n.coucher_ts)}`] : null,
      ]} />
      <p className="petit att" style={{ margin: '14px 0 0' }}>OpenWeatherMap, {age(ts, maintenant)}</p>
    </Carte>
  );
}

const COURBES = [['temperature', 'Température'], ['pluie', 'Pluie'], ['vent', 'Vent']] as const;
const TRACES = { temperature: ['temperature_c', '--m-chaud', temperature, (v: number) => `${v}°`], pluie: ['pluie_mm', '--m-frais', mm, (v: number) => `${nombre(v, v % 1 ? 1 : 0)} mm`], vent: ['vent_kmh', '--m-autres', kmh, (v: number) => `${v}`] } as const;
function Heures({ m, maintenant }: { m: Document; maintenant: number }) {
  const [vue, setVue] = useChoix('maison.meteo', COURBES), [cle, couleur, format, axe] = TRACES[vue], nom = COURBES.find((x) => x[0] === vue)![1];
  const l = m.heures, pas = m.pas_h * H, de = l[0]?.ts ?? maintenant, a = Math.min(de + 48 * H, l[l.length - 1]?.ts ?? maintenant), traces = useMemo(() => [{ nom, couleur, aire: vue === 'pluie', valeurs: l.filter((h) => h.ts <= a).map((h) => [h.ts, h[cle]] as [number, Nombre]) }], [l, vue]);
  if (!l.length) return <Carte titre="Heure par heure" ordre={2}><Vide icone="cloud-off" texte="Pas de prévision heure par heure." /></Carte>;
  return (
    <Carte titre="Heure par heure" ordre={2} plus={<Segments classe="pousse" libelle="Ce que montre la courbe" valeurs={COURBES} actif={vue} surChoix={setVue} />}>
      <ol className="heures-m" tabIndex={0} aria-label="Prochaines 24 heures">
        {l.slice(0, 24 / m.pas_h).map((h) => {
          const ici = h.ts <= maintenant && maintenant < h.ts + pas;
          return <li key={h.ts} className={ici ? 'ici' : undefined} title={`${nomCiel(h.ciel)}, vent ${kmh(h.vent_kmh)}`}><span className="petit att">{ici ? 'Maint.' : `${new Date(h.ts).getHours()} h`}</span><Icone nom={iconeCiel(h.ciel, h.nuit)} /><b className="tab">{degre(h.temperature_c)}</b><span className="petit pluie-m tab">{(h.pluie_pct ?? 0) >= 10 ? pourcent(h.pluie_pct) : ''}</span></li>;
        })}
      </ol>
      <Courbes traces={traces} libelle={`${nom} des prochaines 48 heures`} de={de} a={a} format={format} axeY={axe} libre={vue === 'temperature'} hauteur={172} />
    </Carte>
  );
}

/** Aujourd'hui : le nombre de l'Accueil (compteur, puis reste prévu), juste même si la courbe du jour a un trou. */
const soleilDe = (jour: string, maintenant: number, prevu: Nombre | undefined, plan: Plan | null | undefined): Nombre => (jour === cleJour(maintenant) ? prevu : plan?.jours.find((x) => x.jour === jour)?.soleil_kwh) ?? null;

function Jour({ j, jours, soleil, maintenant }: { j: MeteoJour; jours: MeteoJour[]; soleil: Nombre; maintenant: number }) {
  const t = jourDe(j.jour)!, nom = j.jour === cleJour(maintenant) ? 'Aujourd’hui' : j.jour === cleJour(minuit(maintenant, 1)) ? 'Demain' : jourLong(t).split(' ').slice(0, 2).join(' '), p = place(j, jours);
  return (
    <div className="rang jour-m">
      <span className="fort">{nom}</span><Icone nom={iconeCiel(j.ciel)} />
      <span className="col" style={{ gap: 0 }}><span>{j.texte || nomCiel(j.ciel)}</span><span className="petit att tab">{[(j.pluie_pct ?? 0) >= 10 && `${pourcent(j.pluie_pct)} de risque de pluie${j.pluie_mm ? `, ${mm(j.pluie_mm)}` : ''}`, soleil !== null && `soleil ${energie(soleil)}`].filter(Boolean).join(' · ')}</span></span>
      <span className="tab att droite">{degre(j.min_c)}</span><span className="etendue-m" aria-hidden="true">{p && <i style={{ left: `${p.gauche}%`, width: `${p.largeur}%` } as CSSProperties} />}</span><b className="tab">{degre(j.max_c)}</b>
    </div>
  );
}
