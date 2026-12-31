import { lazy, Suspense, useState } from 'react';
import { Interrupteur } from '../../composants/Interrupteur';
import { useActives, useCommande, usePoints, useSujet } from '../../crochets';
import { apparente, compteurKwh, courantFin, energie, frequence, nombre, puissance, tensionPack } from '../../format';
import type { Objet } from '../../types';
import { Echec } from './Communs';
import { Empeche } from './Lampe';

const Fenetre = lazy(() => import('../../composants/Fenetre').then((m) => ({ default: m.Fenetre })));
const RELAIS: Record<string, string> = { relais: 'Marche', canal1_relais: 'DEYE-2 (voie 1)', canal2_relais: 'DEYE-1 (voie 2)' };
/** Ce que coupe un départ dont on sait ce qu'il alimente. */
const COUPE: Record<string, string> = {
  'tasmota:1': 'Les trois climatiseurs s’arrêtent, même en pleine chauffe, jusqu’à ce que vous le remettiez en marche. S’ils tournent, arrêtez-les d’abord dans Confort.',
  'tasmota:6': 'Le chauffe-eau n’est plus alimenté : il ne chauffera plus l’eau tant que vous ne l’aurez pas remis en marche.',
};
/** Relais qui se commandent d'ici ; aucun : le départ ne se coupe qu'au tableau. */
export const relaisDe = (o: Objet): string[] => o.points.filter((p) => p.cle in RELAIS && p.actions.length > 0).map((p) => p.cle);

/** Ce que mesurent un départ (Tongou), un compteur (ET112) ou les voies des DEYE, relu toutes les 5 s ; vide pour les autres appareils. */
export function useMesures(id: string): (readonly [string, string])[] {
  const r = useSujet('reseaux'), d = r?.departs.find((x) => x.id === id), c = r?.compteurs.find((x) => x.id === id), x = d ?? c;
  if (r && id === 'shelly:1') return r.micro.canaux.flatMap((v) => [[v.nom, `${puissance(v.puissance_w)} · ${v.tension_v == null ? 'tension non mesurée' : tensionPack(v.tension_v)} · ${courantFin(v.courant_a)}`], [`${v.nom}, depuis la pose`, compteurKwh(v.total_kwh)]] as const);
  if (!x) return [];
  return [
    ...(d ? [['Hier', energie(d.hier_kwh)], ['Depuis la pose', compteurKwh(d.total_kwh)]] as const : []),
    ...(c ? [['Énergie importée', compteurKwh(c.importee_kwh)], ['Énergie exportée', compteurKwh(c.exportee_kwh)]] as const : []),
    ['Tension', tensionPack(x.tension_v)], ['Courant', courantFin(x.courant_a)], ...(c ? [['Fréquence', frequence(c.frequence_hz)] as const] : []),
    ['Puissance apparente', apparente(x.apparente_va)], ['Facteur de puissance', nombre(x.facteur, 2)],
  ];
}

/** Départ du tableau électrique (Tongou, voies du Shelly des DEYE) : couper demande toujours, et dit ce que cela arrête. */
export function Depart({ o, joignable }: { o: Objet; joignable: boolean }) {
  const actives = useActives(), micro = useSujet('reseaux')?.micro, relais = relaisDe(o), deye = o.id.startsWith('shelly:');
  return (
    <div className="col" style={{ gap: 14 }}>
      {relais.map((c) => <Relais key={c} o={o} cle={c} seul={relais.length === 1} deye={deye} />)}
      <Echec objet={o.id} cles={relais} /><Empeche joignable={joignable} actives={actives} />
      {deye && micro?.en_service === false && <p className="petit att" style={{ margin: 0 }}>La règle tient les DEYE coupés{micro.coupee_par ? ` (${micro.coupee_par})` : ''} : une voie remise en marche attendra qu’elle les relance.</p>}
    </div>
  );
}

function Relais({ o, cle, seul, deye }: { o: Objet; cle: string; seul: boolean; deye: boolean }) {
  const w = deye ? cle.replace('relais', 'power_w') : 'power_w', lire = usePoints(o.id, [cle, w]), actives = useActives(), [c, envoyer] = useCommande(o.id, cle), [demande, setDemande] = useState(false);
  const lu = lire(cle), p = lire(w)?.v, marche = c.etape === 'demande' ? c.voulu === true : lu?.v === true, nom = seul ? o.court : RELAIS[cle];
  const consequence = deye
    ? 'La voie reste coupée jusqu’à ce que vous la remettiez en marche, même quand le soleil revient.'
    : COUPE[o.id] ?? 'Tout ce qui est branché sur ce départ s’arrête. Si le Pi5 ou la box en fait partie, vous ne pourrez plus le remettre en marche d’ici : il faudra le bouton du disjoncteur, au tableau.';
  return (
    <>
      <div className="ligne"><span className="fort">{RELAIS[cle]}</span><span className="pousse"><Interrupteur marche={marche} libelle={nom} desactive={actives !== 'oui' || !lu?.d || typeof lu.v !== 'boolean'} surChoix={(v) => (v ? envoyer(true) : setDemande(true))} /></span></div>
      {demande && <Suspense fallback={null}><Fenetre titre={`Couper « ${nom} » ?`} texte={`${typeof p === 'number' ? `${puissance(p)} en ce moment. ` : ''}${consequence}`} action="Couper" sinon="Laisser en marche" danger surAction={() => envoyer(false)} surFermeture={() => setDemande(false)} /></Suspense>}
    </>
  );
}
