import { useMemo } from 'react';
import { useHistorique, useMaintenant, useSujet } from '../crochets';
import { Cuve } from '../dessins/Cuve';
import { auPlus, creneauEau, MODES_EAU } from '../ecrans/confort/calculs';
import { ABSENT, age, consigne, energie, heure, pourcent, puissance } from '../format';
import { Lien } from '../routes';
import { Carte } from './Carte';
import { Paires } from './Listes';
import { Silhouette } from './Silhouette';
import { useVersFeuille } from './Tuile';
import { Puce } from './TuileVue';
import { Vide } from './Vide';

const ID = 'lg:chauffe-eau', RELU_MS = 15 * 60000;
/** Le chauffe-eau : température, mode, et surtout pourquoi il ne chauffe pas (ecrans/04-confort.md § 4). */
export function EtatEau() {
  const e = useSujet('eau'), maintenant = useMaintenant(60000), { donnees: d } = useHistorique([`${ID}/temp_c`], 168), vers = useVersFeuille();
  const max = useMemo(() => auPlus(d?.series[0]?.valeurs ?? []), [d]);
  if (!e) return <Silhouette hauteur={220} />;
  if (e.q === 'absente') return <Vide icone="cloud-off" texte="Le chauffe-eau n’a pas encore donné de nouvelles." />;
  const raison = e.raison, chauffe = e.mode === 'HEAT_PUMP' || e.mode === 'TURBO', titre = e.mode ? MODES_EAU[e.mode][0] : 'Mode inconnu', vieille = e.lu_ts !== null && maintenant - e.lu_ts > RELU_MS;
  return (
    <div className="eau">
      <Cuve temperature={e.temperature_c} cible={e.cible_c} />
      <div className="dit">
        <div className={chauffe ? 'fort' : 'petit att'}>{titre}{e.repli && <> <Puce texte="Règle de secours" /></>}</div>
        {raison && <div className={chauffe ? 'petit' : 'raison'}>{raison}</div>}
        {e.repli && <div className="petit att">energy-manager décide seul : le programme ne répond pas.</div>}
        <div className="petit att tab">Cible {consigne(e.cible_c)} · {puissance(e.puissance_w)} · {energie(e.jour_kwh)} aujourd’hui</div>
        {vieille && <div className="petit att">Température lue {age(e.lu_ts, maintenant)}.</div>}
      </div>
      <div className="suite col" style={{ gap: 12 }}>
        <Paires liste={[['Prochain créneau', creneauEau(e.prochain, maintenant)], ...(e.garantie ? [['Chauffe garantie', e.garantie] as [string, string]] : []), ['Batterie minimum pour chauffer', pourcent(e.soc_min_pct)], ['Au plus chaud cette semaine', max ? `${consigne(max[1])}, ${heure(max[0], maintenant)}` : ABSENT]]} />
        <div className="actions" style={{ marginTop: 0 }}><Lien className="btn" vers={vers('chauffe-eau-programme', 'reglages')}>Régler</Lien></div>
      </div>
    </div>
  );
}
export function CarteEau({ classe, ordre, sous }: { classe?: string; ordre?: number; sous?: string }) {
  const q = useSujet('eau')?.q;
  return <Carte titre="Eau chaude" classe={classe} ordre={ordre} plus={<>{sous && <span className="petit att">{sous}</span>}{q === 'perimee' && <span className="pousse"><Puce icone="clock-3" qualite="perimee" texte="Dernières valeurs connues" /></span>}</>}><EtatEau /></Carte>;
}
