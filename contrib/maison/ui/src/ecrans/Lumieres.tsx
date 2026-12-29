import { Entete } from '../composants/Entete';
import { Attente } from '../composants/Silhouette';
import { Tuile } from '../composants/Tuile';
import { Vide } from '../composants/Vide';
import { useActives, useSujet, useValeurs } from '../crochets';
import { eteindre, useExtinction } from '../extinction';
import type { Objet } from '../types';
import { etatLampe, phraseLumieres, pilotee, sections } from './lumieres/calculs';

export default function Lumieres() {
  const r = useSujet('registre'), automatismes = useSujet('automatismes'), actives = useActives(), e = useExtinction();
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
    </>
  );
}
