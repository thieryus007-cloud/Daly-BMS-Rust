import { useEffect, useRef, useState, type KeyboardEvent } from 'react';
import { Carte } from '../../composants/Carte';
import { Icone } from '../../composants/Icone';
import { Interrupteur } from '../../composants/Interrupteur';
import { Segments } from '../../composants/Segments';
import { Vide } from '../../composants/Vide';
import { Lien, remplacer } from '../../routes';
import type { Piece, Registre } from '../../types';
import { adresse, etiqueter, fichier, type Niveau, type Sommaire } from './etages';
import { Temps, useInstant } from './Defilement';
import type { Vue } from './scene';
import '../../styles/maquette.css';

type Etat = 'attente' | 'prete' | 'sans-volume' | 'absente';
const ECHECS = { 'sans-volume': 'Ce navigateur ne sait pas afficher la maquette en volume.', absente: 'La maquette ne se charge pas.' };

/** La maison en volume : entière, étages écartés, ou un seul niveau avec les valeurs de ses pièces. */
export default function Maquette({ s, niveau, registre, pieces }: { s: Sommaire; niveau: Niveau | null; registre: Registre; pieces: Record<string, Piece> }) {
  const hote = useRef<HTMLDivElement>(null), vue = useRef<Vue | null>(null), noms = useRef<(HTMLElement | null)[]>([]), [etat, setEtat] = useState<Etat>('attente'), [ecarte, setEcarte] = useState(false), id = niveau?.id ?? null;
  const instant = useInstant(s, registre, pieces);
  const niveaux = [['', 'Maison'], ...s.niveaux.map((n) => [n.id, n.nom] as const)] as const;
  useEffect(() => {
    let fini = false;
    const placer = (l: { x: number; y: number }[]) => l.forEach(({ x, y }, i) => { const n = noms.current[i]; if (n) { n.style.transform = `translate(-50%, -50%) translate(${x.toFixed(1)}px, ${y.toFixed(1)}px)`; n.style.visibility = 'visible'; } });
    import('./scene').then(({ ouvrir }) => (hote.current ? ouvrir(hote.current, fichier(s.modele), s, placer) : null)).then((v) => { if (fini) v?.fermer(); else if (v) { vue.current = v; setEtat('prete'); } })
      .catch((e: unknown) => { if (!fini) setEtat(/WebGL/i.test(String(e)) ? 'sans-volume' : 'absente'); });
    return () => { fini = true; vue.current?.fermer(); vue.current = null; };
  }, [s]);
  useEffect(() => { if (etat === 'prete') vue.current?.montrer(id, ecarte); }, [etat, id, ecarte]);
  const touche = (e: KeyboardEvent) => { const d = { ArrowLeft: -15, ArrowRight: 15 }[e.key]; if (d && e.target === e.currentTarget) { e.preventDefault(); vue.current?.tourner(d); } };
  if (etat === 'sans-volume' || etat === 'absente') return <Carte titre="Maquette 3D"><Vide icone="layers" texte={ECHECS[etat]} action={<Lien className="btn" vers={adresse('plans', id)}>Voir les plans</Lien>} /></Carte>;
  return (
    <Carte titre={niveau?.nom ?? 'Toute la maison'} plus={<Segments classe="pousse niveaux-m" libelle="Partie montrée" valeurs={niveaux} actif={id ?? ''} surChoix={(n) => remplacer(adresse('maquette', n))} />}>
      <div ref={hote} className="maquette" data-etat={etat} role="group" tabIndex={0} aria-label={`Maquette : ${niveau?.nom ?? 'toute la maison'}. Flèches gauche et droite pour tourner.`} onKeyDown={touche}>
        {etat === 'attente' ? <p className="voile-m att">Chargement de la maquette…</p>
          : <span className="tourner"><button type="button" className="btn carre" aria-label="Tourner vers la gauche" onClick={() => vue.current?.tourner(-30)}><Icone nom="rotate-ccw" /></button><button type="button" className="btn carre" aria-label="Tourner vers la droite" onClick={() => vue.current?.tourner(30)}><Icone nom="rotate-cw" /></button></span>}
        {etat === 'prete' && s.noms.map((n, i) => {
          if (n.niveau !== id) return null;
          const e = etiqueter(n, registre, instant.pieces), dedans = <>{e.presence && <i className="la" title="Quelqu’un"><span className="hors-vue">Quelqu’un</span></i>}<b>{e.nom}</b>{e.temperature && <span className="tab">{e.temperature}</span>}{e.allumee && <span className="lampe-m" title="Lampe allumée"><Icone nom="lightbulb" /><span className="hors-vue">Lampe allumée</span></span>}</>;
          const ref = (x: HTMLElement | null) => { noms.current[i] = x; };
          return <span key={e.cle} ref={ref} className="nom-m">{e.vers ? <Lien vers={e.vers}>{dedans}</Lien> : <span>{dedans}</span>}</span>;
        })}
      </div>
      {etat === 'prete' && <Temps i={instant} />}
      <div className="ligne pied-m">
        <span className="petit att">{['Glissez pour tourner, pincez ou utilisez la molette pour approcher.', niveau ? niveau.note : s.note].filter(Boolean).join(' ')}</span>
        {!niveau && <span className="ligne pousse"><span className="petit">Étages écartés</span><Interrupteur marche={ecarte} surChoix={setEcarte} libelle="Étages écartés" /></span>}
      </div>
    </Carte>
  );
}
