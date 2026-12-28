import type { CSSProperties } from 'react';
import { Carte } from '../../composants/Carte';
import { Feuille } from '../../composants/Feuille';
import { Silhouette } from '../../composants/Silhouette';
import { Tableau } from '../../composants/Tableau';
import { Puce } from '../../composants/TuileVue';
import { useMaintenant, useSujet } from '../../crochets';
import { jourCourt } from '../../dates';
import { Cellules } from '../../dessins/Cellules';
import { Empile } from '../../dessins/Empile';
import { Flux } from '../../dessins/Flux';
import { ecart, energie as kwh, heure, hhmm, minuit, nombre, pourcent, puissance, puissanceSignee, temperature } from '../../format';
import { aller, remplacer, useRoute } from '../../routes';
import type { Energie, Plan } from '../../types';
import { USAGES } from '../../usages';
import { heuresDuPlan, prochaines } from './calculs';
import { Charge, Ligne } from '../../composants/Listes';

const ANCIEN_MS = 2 * 3600000;

export default function Maintenant() {
  const e = useSujet('synthese')!.energie, b = useSujet('batteries'), plan = useSujet('plan'), solaire = useSujet('solaire'), maintenant = useMaintenant(60000), { parametres } = useRoute();
  const vieux = plan !== undefined && maintenant - plan.emis_ts > ANCIEN_MS;
  return (
    <div className="grille">
      <Carte classe="g-12" titre="Où va l’énergie" plus={e.q === 'perimee' && <Puce icone="clock-3" qualite="perimee" texte="Dernières valeurs connues" />} lien={{ texte: 'Synoptique détaillé', vers: '/energie/synoptique' }}><Flux e={e} /></Carte>
      <div className="g-7 pile">
        <Carte titre="Batteries" lien={{ texte: 'Détail', vers: '/energie/batteries' }}>
          {!b ? <Silhouette hauteur={120} /> : (
            <div className="packs">
              {b.packs.map((p) => (
                <div key={p.id} className="pack">
                  <div className="ligne"><span className="fort">{p.court}</span><span className="pousse fort tab">{pourcent(p.soc_pct)}</span></div>
                  <Charge pct={p.soc_pct} nom={p.court} /><Cellules p={p} />
                  <div className="petit att tab">{p.q === 'perimee' ? 'Le BMS ne répond plus' : `Écart ${ecart(p.ecart_mv)} · ${temperature(p.temp_max_c)} · ${nombre(p.cycles)} cycles`}</div>
                </div>
              ))}
            </div>
          )}
        </Carte>
        <Carte titre="Les prochaines 48 heures" plus={<Puce qualite="prevue" texte={vieux ? `Calculée ${heure(plan.emis_ts, maintenant)}` : 'Prévision'} />} lien={plan && { texte: 'Plan complet', vers: '/energie?feuille=plan' }}>
          <div className="liste">{prochaines(vieux ? undefined : plan, e, solaire?.demain ?? null, b?.reserve_pct ?? 20, maintenant).map((x) => <Ligne key={x.icone} {...x} />)}</div>
          {!plan && <div className="petit att">Le plan d’énergie n’a pas encore répondu.</div>}
        </Carte>
      </div>
      <Repartition e={e} />
      {parametres.get('feuille') === 'plan' && plan && <PlanComplet plan={plan} maintenant={maintenant} />}
    </div>
  );
}

function Repartition({ e }: { e: Energie }) {
  const parts = USAGES.map((u) => ({ ...u, v: e.usages.find((x) => x.id === u.id)?.jour_kwh ?? null })), total = e.maison_jour_kwh, tout = parts.reduce((s, p) => s + (p.v ?? 0), 0);
  return (
    <Carte classe="g-5" titre="Où est partie l’énergie" lien={{ texte: 'Usages', vers: '/energie/usages' }}>
      <div className="col" style={{ gap: 10, marginBottom: 8 }}>
        <div className="ligne" style={{ alignItems: 'baseline' }}><span className="grand tab">{nombre(total, 1)}</span><span className="att">kWh depuis minuit</span></div>
        <Empile libelle="Part de chaque usage depuis minuit" parts={parts.map((p) => ({ cle: p.id, couleur: p.couleur, v: p.v ?? 0 }))} />
      </div>
      <div className="liste">
        {parts.map((p) => (
          <div key={p.id} className="rang court">
            <i className="cle" style={{ background: `var(${p.couleur})` } as CSSProperties} /><span>{p.nom}</span><span className="tab fort">{kwh(p.v)}</span>
            <span className="tab att petit part">{p.v !== null && tout ? pourcent((100 * p.v) / tout) : ''}</span>
          </div>
        ))}
      </div>
    </Carte>
  );
}

/** Le plan de santuario-planificateur, heure par heure ; un appui ailleurs le ferme. */
function PlanComplet({ plan, maintenant }: { plan: Plan; maintenant: number }) {
  const lignes = heuresDuPlan(plan, maintenant).map((h) => [`${h.debut >= minuit(maintenant, 1) ? `${jourCourt(h.debut)} ` : ''}${hhmm(h.debut)}`, puissance(h.soleil), puissance(h.maison), puissanceSignee(h.batterie), pourcent(h.soc), h.etat]);
  return (
    <Feuille large surtitre="Prévision, 48 heures" titre="Plan d’énergie" surFermeture={() => remplacer('/energie')}>
      <div className="petit att">Calculé à {heure(plan.emis_ts, maintenant)}. Aucune commande ne part de ce tableau.</div>
      <Tableau titre="Plan heure par heure" colonnes={['Heure', 'Soleil', 'Maison', 'Batterie', 'Charge', 'État']} lignes={lignes} />
      <button className="btn" onClick={() => aller('/energie/jour')}>Voir la journée</button>
    </Feuille>
  );
}
