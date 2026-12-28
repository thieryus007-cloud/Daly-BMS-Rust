import { useCallback, useEffect, useRef, useState } from 'react';
import { Entete } from '../composants/Entete';
import { Icone } from '../composants/Icone';
import { Attente } from '../composants/Silhouette';
import { Tuile } from '../composants/Tuile';
import { Vide } from '../composants/Vide';
import { commandes, useActives, useSujet, useValeurs } from '../crochets';
import type { Objet } from '../types';
import { bilan, etatLampe, parPaquets, phraseLumieres, pilotee, sections } from './lumieres/calculs';

const ANNULER_MS = 10000, ENSEMBLE = 4;
interface Extinction { texte: string; eteintes: string[]; en_cours: boolean }

/** Éteint plusieurs lampes d'un geste, puis laisse dix secondes pour revenir en arrière. */
function useExtinction() {
  const [e, setE] = useState<Extinction | null>(null), minuterie = useRef(0), vivant = useRef(true);
  useEffect(() => { vivant.current = true; return () => { vivant.current = false; clearTimeout(minuterie.current); }; }, []);
  const poser = useCallback((x: Extinction | null, ms = 0) => { if (!vivant.current) return; clearTimeout(minuterie.current); setE(x); if (ms) minuterie.current = window.setTimeout(() => setE(null), ms); }, []);
  const demander = (l: string[], on: boolean) => parPaquets(l, ENSEMBLE, (id) => { void commandes.envoyer(id, 'on', on); return commandes.finie(id, 'on'); });
  const eteindre = async (l: Objet[]) => {
    poser({ texte: `Extinction de ${l.length} lampe${l.length > 1 ? 's' : ''}…`, eteintes: [], en_cours: true });
    const ok = await demander(l.map((o) => o.id), false), eteintes = l.filter((_, i) => ok[i]).map((o) => o.id);
    poser({ texte: bilan(eteintes.length, l.filter((_, i) => !ok[i]).map((o) => o.court)), eteintes, en_cours: false }, ANNULER_MS);
  };
  const annuler = () => { const l = e?.eteintes ?? []; poser(null); void demander(l, true); };
  return { e, eteindre, annuler };
}

export default function Lumieres() {
  const r = useSujet('registre'), automatismes = useSujet('automatismes'), actives = useActives(), { e, eteindre, annuler } = useExtinction();
  const l = r ? sections(r) : [], toutes = l.flatMap((s) => s.lampes), lire = useValeurs(toutes.map((o) => `${o.id}/on`));
  if (!r) return <Attente />;
  const etat = (o: Objet) => etatLampe((c) => lire(`${o.id}/${c}`)), allumees = (x: Objet[]) => x.filter((o) => etat(o) === 'allumee'), a = allumees(toutes);
  const bouton = (texte: string, lampes: Objet[], classe: string) => actives !== 'non' && <button type="button" className={classe} disabled={actives === 'coupe' || e?.en_cours} onClick={() => void eteindre(lampes)}>{texte}</button>;
  return (
    <>
      <Entete titre="Lumières" phrase={toutes.length ? phraseLumieres(toutes.map((o) => ({ etat: etat(o), intermittent: o.intermittent }))) : undefined} droite={a.length > 0 && <div className="pousse">{bouton('Tout éteindre', a, 'btn')}</div>} />
      {!toutes.length && <Vide icone="lightbulb" texte="Aucune lampe n’est inscrite dans la maison." />}
      <div className="pile">
        {l.map((s) => { const x = allumees(s.lampes); return (
          <section key={s.id} aria-label={s.nom}>
            <div className="titre"><h2>{s.nom}</h2>{x.length >= 2 && <span className="pousse">{bouton('Éteindre l’étage', x, 'lien')}</span>}</div>
            <div className="tuiles trois">{s.lampes.map((o) => <Tuile key={o.id} objet={o.id} taille="large" automatique={pilotee(o.id, automatismes)} />)}</div>
          </section>
        ); })}
      </div>
      {e && <div className="annonce" role="status"><Icone nom="lightbulb" /><span>{e.texte}</span>{e.eteintes.length > 0 && <button type="button" onClick={annuler}>Annuler</button>}</div>}
    </>
  );
}
