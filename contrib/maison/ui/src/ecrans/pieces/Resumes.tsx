import { Carte } from '../../composants/Carte';
import { Jauge } from '../../composants/Chiffre';
import { Charge, Paires } from '../../composants/Listes';
import { Silhouette } from '../../composants/Silhouette';
import { Puce } from '../../composants/TuileVue';
import { usePoint, useSujet } from '../../crochets';
import { Courbe } from '../../dessins/Courbe';
import { ABSENT, irradiance, nombre, pourcent, puissance, puissanceSignee } from '../../format';
import type { Objet } from '../../types';

/** Résumés des pièces techniques ; le détail est dans l'écran Énergie (ecrans/03-pieces.md § 3). */
export function ResumeBatteries({ ordre }: { ordre: number }) {
  const b = useSujet('batteries');
  return (
    <Carte titre="Batteries" ordre={ordre} lien={{ texte: 'Détail', vers: '/energie/batteries' }}>
      {!b ? <Silhouette hauteur={170} /> : (
        <div className="col" style={{ gap: 12 }}>
          <div className="ligne" style={{ alignItems: 'baseline' }}><span className="grand tab">{pourcent(b.soc_pct)}</span><span className="att tab">{puissanceSignee(b.puissance_w)}</span></div>
          <Charge pct={b.soc_pct} reserve={b.reserve_pct} nom="de la batterie" />
          <div className="packs">{b.packs.map((p) => <div key={p.id} className="col" style={{ gap: 6 }}><div className="ligne petit"><span>{p.court}</span><span className="pousse fort tab">{pourcent(p.soc_pct)}</span></div><Charge pct={p.soc_pct} nom={p.court} /></div>)}</div>
        </div>
      )}
    </Carte>
  );
}
export function ResumeEnergie({ ordre }: { ordre: number }) {
  const e = useSujet('synthese')?.energie, r = useSujet('reseaux'), d = r?.micro;
  return (
    <Carte titre="Énergie" ordre={ordre} lien={{ texte: 'Détail', vers: '/energie' }}>
      {!e || !r ? <Silhouette hauteur={180} /> : <Paires liste={[['Soleil', puissance(e.soleil_w)], ['Maison', puissance(e.maison_w)], ['Source du commutateur', r.ats.source ?? ABSENT], ['DEYE', d?.en_service === null || !d ? ABSENT : d.en_service ? 'En service' : `Coupés${d.coupee_par ? ` par ${d.coupee_par}` : ''}`]]} />}
    </Carte>
  );
}
const watts = (v: number) => nombre(v);
export function Soleil({ objet: o, ordre }: { objet: Objet; ordre: number }) {
  const v = usePoint(`${o.id}/irradiance_wm2`);
  return (
    <Carte titre="Ensoleillement" ordre={ordre}>
      <div className="grand tab" style={{ marginBottom: 10 }}>{irradiance(typeof v?.v === 'number' ? v.v : null)}</div>
      <Courbe points={[{ point: `${o.id}/irradiance_wm2`, nom: 'Ensoleillement', couleur: '--m-solaire', aire: true }]} heures={24} libelle="Ensoleillement, 24 heures" format={irradiance} axeY={watts} />
    </Carte>
  );
}
/** L'unité extérieure, commune aux trois climatiseurs : ce qu'elle consomme et ce qu'elle a le droit de consommer. */
export function BudgetClim({ ordre, classe }: { ordre?: number; classe?: string }) {
  const b = useSujet('clim')?.budget;
  return (
    <Carte titre="Unité extérieure" classe={classe} ordre={ordre} plus={b?.q === 'perimee' && <Puce icone="clock-3" qualite="perimee" texte="Dernières valeurs connues" />}>
      {!b ? <Silhouette hauteur={120} /> : (
        <div className="col" style={{ gap: 12 }}>
          <div className="ligne" style={{ alignItems: 'baseline', flexWrap: 'wrap' }}><span className="grand tab">{puissance(b.puissance_w)}</span><span className="att tab">{b.budget_w === null ? '' : `sur ${nombre(b.budget_w)} W`}</span></div>
          {b.puissance_w !== null && b.budget_w !== null && <div style={{ '--c': 'var(--m-clim)' } as React.CSSProperties}><Jauge classe="large" valeur={b.moyenne_w ?? b.puissance_w} max={b.budget_w} repere={b.depart_sous_w ?? undefined} libelle="Puissance moyenne sur le budget, en watts" /></div>}
          <div className="petit att">Moyenne de 15 min : {puissance(b.moyenne_w)}.{b.depart_sous_w !== null && ` Au-dessus de ${nombre(b.depart_sous_w)} W, aucune unité ne démarre.`}</div>
        </div>
      )}
    </Carte>
  );
}
