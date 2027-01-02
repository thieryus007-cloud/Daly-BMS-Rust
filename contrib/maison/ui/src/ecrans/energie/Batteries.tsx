import { useMemo, type CSSProperties } from 'react';
import { Carte } from '../../composants/Carte';
import { Jauge } from '../../composants/Chiffre';
import { Icone } from '../../composants/Icone';
import { Segments, useChoix } from '../../composants/Segments';
import { Silhouette } from '../../composants/Silhouette';
import { Puce } from '../../composants/TuileVue';
import { useMaintenant, useSujet } from '../../crochets';
import { Cellules, Tensions } from '../../dessins/Cellules';
import { Courbe } from '../../dessins/Courbe';
import { ABSENT, age, courant, ecart, heure, nombre, pourcent, puissance, puissanceSignee, tensionCellule, tensionPack } from '../../format';
import { pageExistante } from '../../routes';
import type { Batteries as Donnees, Pack } from '../../types';
import { autonomie, direUsure, ecartReel, partages } from './calculs';
import { Charge, Paires } from '../../composants/Listes';

const DUREES = [['24', '24 h'], ['72', '3 j'], ['168', '7 j']] as const;
const SOC = [{ point: 'victron:smartshunt/soc_pct', nom: 'Charge', couleur: '--m-batterie' }], PUISSANCE = [{ point: 'victron:smartshunt/power_w', nom: 'Puissance', couleur: '--m-batterie', aire: true }];
const kw = (v: number) => `${nombre(v / 1000, Math.abs(v) % 1000 ? 1 : 0)} kW`, pct = (v: number) => `${v} %`;

export default function Batteries() {
  const b = useSujet('batteries'), e = useSujet('synthese')!.energie, maintenant = useMaintenant(60000), [duree, setDuree] = useChoix('maison.batteries', DUREES);
  const reserve = b?.reserve_pct ?? 20, reperes = useMemo(() => [{ v: reserve, nom: `réserve ${reserve} %` }], [reserve]);
  if (!b) return <Silhouette hauteur={420} />;
  const vide = b.puissance_w !== null && b.puissance_w < -15, suite = vide ? autonomie(b.autonomie_min) : e.pleine_ts && (b.puissance_w ?? 0) > 15 ? `pleine vers ${heure(e.pleine_ts, maintenant)}` : null;
  return (
    <div className="grille">
      <Carte classe="g-12" titre="La batterie" plus={b.q === 'perimee' && <Puce icone="clock-3" qualite="perimee" texte="Dernières valeurs connues" />}>
        <div className="col" style={{ gap: 10 }}>
          <div className="ligne" style={{ flexWrap: 'wrap', alignItems: 'baseline', gap: '4px 18px' }}><span className="geant tab">{pourcent(b.soc_pct)}</span><span className="tab">{tensionPack(b.tension_v)} · {courant(b.courant_a)} · {puissanceSignee(b.puissance_w)}</span>{suite && <span className="att">{suite}</span>}</div>
          <Charge pct={b.soc_pct} reserve={reserve} nom="de la batterie" />
          {ecartReel(b.soc_pct, b.reelle) && <div className="ligne"><Icone nom="info" /><span>{ecartReel(b.soc_pct, b.reelle)}</span></div>}
          <div className="petit att">Le trait marque la réserve de {pourcent(reserve)}. Capacité : {nombre(b.capacite_wh / 1000, 1)} kWh.</div>
        </div>
      </Carte>
      <Carte classe="g-12" titre="Évolution" plus={<Segments classe="pousse" libelle="Durée des courbes" valeurs={DUREES} actif={duree} surChoix={setDuree} />}>
        <div className="petit att">Charge</div>
        <Courbe points={SOC} heures={Number(duree)} libelle="Charge de la batterie" format={pourcent} axeY={pct} libre max={100} reperes={(b.soc_pct ?? 100) < 45 ? reperes : undefined} hauteur={190} />
        <div className="petit att" style={{ marginTop: 10 }}>Puissance : charge au-dessus de zéro, décharge en dessous</div>
        <Courbe points={PUISSANCE} heures={Number(duree)} libelle="Puissance de la batterie" format={puissanceSignee} axeY={kw} hauteur={190} />
      </Carte>
      {b.packs.map((p) => <UnPack key={p.id} p={p} maintenant={maintenant} />)}
      <Partage b={b} />
    </div>
  );
}

function UnPack({ p, maintenant }: { p: Pack; maintenant: number }) {
  const froid = p.alertes.some((x) => /charge basse/i.test(x.libelle)), degres = p.temp_min_c === null || p.temp_max_c === null ? ABSENT : p.temp_min_c === p.temp_max_c ? `${nombre(p.temp_max_c)} °C` : `${nombre(p.temp_min_c)} à ${nombre(p.temp_max_c)} °C`;
  const permis = (v: boolean | null) => (v === null ? 'inconnue' : v ? 'permise' : 'bloquée'), autorise = p.charge_autorisee && p.decharge_autorisee ? 'Permises' : `${permis(p.charge_autorisee)} · ${permis(p.decharge_autorisee)}`;
  const usure = p.usure && direUsure(p.usure);
  // Le BMS et le calcul du reste se confondent presque toujours : le second n'est montré que s'il s'écarte.
  const autre = p.reste_bms_ah !== null && p.reste_ah !== null && Math.abs(p.reste_bms_ah - p.reste_ah) >= 1 ? (["Reste d’après le BMS", `${nombre(p.reste_bms_ah, 1)} Ah`] as const) : null;
  return (
    <Carte classe="g-4" titre={p.nom} plus={p.equilibrage && <Puce texte="Équilibrage" />}>
      <div className="col" style={{ gap: 12 }}>
        <div className="ligne" style={{ alignItems: 'baseline' }}><span className="grand tab">{pourcent(p.soc_pct)}</span><span className="att tab">{nombre(p.reste_ah)} Ah sur {nombre(p.capacite_ah)}</span></div>
        <Charge pct={p.soc_pct} nom={p.court} />
        {p.q === 'perimee' && <div className="petit att ligne"><Icone nom="clock-3" />Vu {age(p.ts, maintenant)}</div>}
        {p.charge_autorisee === false && <Puce classe="alarme" icone="triangle-alert" texte="Charge bloquée par le BMS" />}
        {p.decharge_autorisee === false && <Puce classe="alarme" icone="triangle-alert" texte="Décharge bloquée par le BMS" />}
        <Paires liste={[['Tension, courant', `${tensionPack(p.tension_v)} · ${courant(p.courant_a)}`], ['Puissance', puissance(p.puissance_w)], ['Charge et décharge', autorise], autre, p.reelle && ['Charge recomptée', `${pourcent(p.reelle.pct)}, à ${p.reelle.marge} points près`], ['Cycles', nombre(p.cycles)], usure && ['Usure', usure.usure], usure?.fin ? ['À remplacer', usure.fin] : null, p.faible && ['Cellule la plus basse', `n° ${p.faible.cellule}, ${ecart(p.faible.ecart_mv)}`], ['Température', degres], ['Électronique', `${nombre(p.temp_mos_c)} °C`]]} />
        <div className="col"><Cellules p={p} /><div className="petit att tab">Écart {ecart(p.ecart_mv)}{[p.cellule_max, p.cellule_min].map((n) => n !== null && ` · C${n} ${tensionCellule(p.cellules_v[n - 1])}`)}</div><Tensions p={p} /><div className="mini att">En volts, cellules 1 à 16 ; barres à l’échelle resserrée.{p.cellules_equilibrees.length > 0 && ' Souligné : en équilibrage.'}</div></div>
        {p.alertes.length > 0 && <div className="petit">{p.alertes.map((x) => <div key={x.libelle}>{x.libelle} · niveau {x.niveau}</div>)}{froid && <div className="att">Le BMS charge plus doucement quand il fait froid.</div>}</div>}
        <a className="lien" href={pageExistante(`:8080/dashboard/bms/${p.id}`)}>Fiche complète<Icone nom="external-link" /></a>
      </div>
    </Carte>
  );
}

function Partage({ b }: { b: Donnees }) {
  const l = partages(b), repos = l.every((p) => p.courant === null);
  const barre = (nom: string, v: number | null, couleur: string, court: string) => (
    <div className="partage"><span className="petit att">{nom}</span><div style={{ '--c': `var(${couleur})` } as CSSProperties}>{v !== null && <Jauge classe="large" valeur={Math.max(0, v)} libelle={`${court}, ${nom.toLowerCase()}`} />}</div><span className="tab fort petit">{pourcent(v)}</span></div>
  );
  return (
    <Carte classe="g-12" titre="Partage du courant">
      <div className="packs">{l.map((p) => <div key={p.id} className="col" style={{ gap: 6 }}><span className="fort">{p.court}</span>{barre('Capacité', p.capacite, '--s-proc-normal', p.court)}{barre('Courant', p.courant, '--m-batterie', p.court)}</div>)}</div>
      <div className="petit att" style={{ marginTop: 14 }}>{repos ? 'La batterie est au repos : aucun courant à partager.' : 'Un pack qui prend beaucoup plus que sa part mérite un regard.'}</div>
    </Carte>
  );
}
