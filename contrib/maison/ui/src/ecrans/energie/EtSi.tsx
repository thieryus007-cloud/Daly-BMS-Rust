import { useMemo, useState, type CSSProperties } from 'react';
import { Carte } from '../../composants/Carte';
import { Paires } from '../../composants/Listes';
import { Segments } from '../../composants/Segments';
import { Silhouette } from '../../composants/Silhouette';
import { Tableau } from '../../composants/Tableau';
import { Vide } from '../../composants/Vide';
import { moisDe, moisLong } from '../../dates';
import { BarresDeux } from '../../dessins/BarresJour';
import { energie as kwh, nombre, pourcent } from '../../format';
import { useLecture } from '../../lecture';
import { essaiVide, jours, phraseEssai, type Annee } from './annee';

const PANNEAUX = [['0', 'Aucun'], ['3.5', '3,5 kWc'], ['7', '7 kWc'], ['10', '10 kWc']] as const;
const BATTERIE = [['0', 'Aucune'], ['628', '628 Ah'], ['1256', '1 256 Ah']] as const;
const CONSO = [['80', '−20 %'], ['100', 'Pareille'], ['125', '+25 %'], ['150', '+50 %']] as const;
const CHAUFFE = [['8', '8 h'], ['10', '10 h'], ['12', '12 h'], ['14', '14 h'], ['22', '22 h']] as const;
const SERIES = [{ cle: 'base', nom: 'Aujourd’hui', couleur: '--s-texte-attenue' }, { cle: 'essai', nom: 'Essai', couleur: '--s-accent' }] as const;

const fleche = (avant: string, apres: string) => `${avant} → ${apres}`, rien = (v: number, f: (v: number) => string) => (v < 0.05 ? '–' : f(v));

/** Une année refaite avec le ciel des douze derniers mois : la maison d'aujourd'hui, et la même avec un changement. */
export default function EtSi() {
  const [pv, setPv] = useState<(typeof PANNEAUX)[number][0]>('7'), [ah, setAh] = useState<(typeof BATTERIE)[number][0]>('0'), [conso, setConso] = useState<(typeof CONSO)[number][0]>('100'), [h, setH] = useState<(typeof CHAUFFE)[number][0]>('12');
  const lu = useLecture<Annee>(`energie/et-si?panneaux_kwc=${pv}&batterie_ah=${ah}&consommation_pct=${conso}&chauffe_h=${h}`, 60), d = lu.donnees;
  const mois = useMemo(() => (d?.mois ?? []).map((m) => ({ jour: m.mois, complet: true, valeurs: { base: m.base.manque_kwh, essai: m.essai.manque_kwh } })), [d]), cles = useMemo(() => mois.map((m) => m.jour), [mois]);
  const choix = (nom: string, s: React.ReactNode) => <div className="col" style={{ gap: 6 }}><span className="att">{nom}</span>{s}</div>;
  return (
    <div className="grille">
      <Carte classe="g-4" titre="Ce que l’on change">
        <div className="col" style={{ gap: 16 }}>
          {choix('Panneaux en plus, inclinés à 28° plein sud', <Segments valeurs={PANNEAUX} actif={pv} surChoix={setPv} libelle="Panneaux en plus" />)}
          {choix('Batterie en plus', <Segments valeurs={BATTERIE} actif={ah} surChoix={setAh} libelle="Batterie en plus" />)}
          {choix('Consommation de la maison', <Segments valeurs={CONSO} actif={conso} surChoix={setConso} libelle="Consommation" />)}
          {choix('Début de la chauffe de l’eau', <Segments valeurs={CHAUFFE} actif={h} surChoix={setH} libelle="Début de la chauffe de l’eau" />)}
        </div>
      </Carte>
      <Carte classe="g-8" titre="Sur une année">
        {d ? (
          <>
            <p className="fort" style={{ margin: '0 0 14px' }}>{phraseEssai(d, essaiVide(pv, ah, conso, h))}</p>
            <BarresDeux cles={cles} jours={mois} series={SERIES} format={kwh} libelle="Énergie manquante par mois, en kWh" mini={20} />
            <div className="legende">{SERIES.map((s) => <span key={s.cle}><i className="carre" style={{ '--c': `var(${s.couleur})` } as CSSProperties} />{s.cle === 'base' ? 'Énergie manquante aujourd’hui' : 'Avec l’essai'}</span>)}</div>
          </>
        ) : lu.erreur ? <Vide texte={lu.erreur} /> : <Silhouette hauteur={260} />}
      </Carte>
      {d && <>
        <Carte classe="g-4" titre="Le bilan">
          <Paires liste={[
            ['Jours à court', fleche(String(d.base.jours_manque), String(d.essai.jours_manque))], ['Énergie manquante', fleche(nombre(d.base.manque_kwh), kwh(d.essai.manque_kwh))], ['Jours batterie pleine', fleche(String(d.base.jours_pleins), String(d.essai.jours_pleins))],
            ['Soleil sans emploi', fleche(nombre(d.base.perdu_kwh), kwh(d.essai.perdu_kwh))], ['Batterie au plus bas', fleche(nombre(d.base.soc_min_pct), pourcent(d.essai.soc_min_pct))],
          ]} />
        </Carte>
        <Carte classe="g-8" titre="Mois par mois">
          <Tableau titre="Mois par mois" colonnes={['Mois', 'À court', 'Essai', 'Il manque', 'Essai', 'Soleil possible', 'Essai']} lignes={d.mois.map((m) => [moisLong(moisDe(m.mois)!), rien(m.base.jours_manque, jours), rien(m.essai.jours_manque, jours), rien(m.base.manque_kwh, kwh), rien(m.essai.manque_kwh, kwh), kwh(m.base.pv_kwh), kwh(m.essai.pv_kwh)])} />
        </Carte>
        <Carte classe="g-12" titre="Comment c’est calculé">
          <div className="col" style={{ gap: 8 }}>
            <p><b>Ciel.</b> Celui des douze derniers mois, quart d’heure par quart d’heure.</p>
            <p><b>Panneaux.</b> Les vôtres aujourd’hui, avec le rendement appris sur vos relevés (écart corrigé : {nombre(Math.abs(d.calage - 1) * 100, 0)} %).</p>
            <p><b>Consommation.</b> Celle de ces dernières semaines, chauffage suivant la température, et une chauffe de l’eau chaque jour ({kwh(d.maison.chauffe_kwh)}).</p>
            <p><b>Jour à court.</b> La batterie est à sa réserve de {pourcent(d.maison.reserve_pct)} et le soleil ne suffit pas.</p>
          </div>
          <p className="att" style={{ margin: '12px 0 0' }}>Une estimation pour comparer, pas une promesse : un autre hiver sera différent, et la climatisation d’été n’y est pas.</p>
        </Carte>
      </>}
    </div>
  );
}
