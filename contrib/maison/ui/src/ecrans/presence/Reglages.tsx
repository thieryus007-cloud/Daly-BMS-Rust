import { useEffect, useState, type ReactNode } from 'react';
import { Carte } from '../../composants/Carte';
import { Choisir } from '../../composants/Choisir';
import { Fenetre } from '../../composants/Fenetre';
import { Glisse } from '../../composants/Glisse';
import { Icone } from '../../composants/Icone';
import { Interrupteur } from '../../composants/Interrupteur';
import { Silhouette } from '../../composants/Silhouette';
import { Vide } from '../../composants/Vide';
import { annoncer, useActives } from '../../crochets';
import { envoyer } from '../../envoi';
import { nombre } from '../../format';
import { useLecture } from '../../lecture';
import { aller } from '../../routes';
import type { PieceRadar, Radar, Registre, ReglageRadar, ReglagesRadar, ZoneRadar } from '../../types';
import { Repli } from '../appareil/Communs';
import { ChoixPiece } from './Ajouter';
import { ABSENCES, adresseValide, bords, defautZone, depuisBords, NOM_ZONE, quart } from './calculs';
import { Plan } from './Plan';

type Faire = (methode: 'POST' | 'PUT' | 'DELETE', suite: string, corps?: unknown, dit?: string) => Promise<string | null>;
const Faute = ({ texte }: { texte: string | null }) => (texte ? <div className="echec-ligne" role="alert"><Icone nom="triangle-alert" /><span>{texte}</span></div> : null);

/** Réglages d'un radar : ce que la maison en fait, puis ce que la carte garde. Rien ne part sans un geste. */
export function Reglages({ r, registre }: { r: Radar; registre: Registre }) {
  const actives = useActives() === 'oui', [tour, setTour] = useState(0), { donnees: d, erreur } = useLecture<ReglagesRadar>(`radars/${r.id}/reglages`, 60, tour);
  const faire: Faire = async (methode, suite, corps, dit) => { const x = await envoyer(methode, `radars/${r.id}${suite}`, corps); if (x.erreur === null && dit) annoncer(dit); setTour((t) => t + 1); return x.erreur; };
  return (
    <>
      {!actives && <div className="note" style={{ marginBottom: 14 }}><Icone nom="info" /><span>Les commandes ne sont pas en service en ce moment : ces réglages se lisent seulement.</span></div>}
      <div className="grille fusion">
        <div className="g-6 pile">
          <General r={r} registre={registre} adresse={d?.adresse} fige={!actives} faire={faire} />
          {d ? <Dimensions key={JSON.stringify(d.piece)} d={d} fige={!actives} faire={faire} /> : <Carte titre="Pièce">{erreur ? <Vide icone="cloud-off" texte={erreur} /> : <Silhouette hauteur={220} />}</Carte>}
        </div>
        <div className="g-6 pile">
          <Carte titre="Mesure">{d ? <Mesure d={d} fige={!actives} faire={faire} /> : erreur ? <Vide icone="cloud-off" texte={erreur} /> : <Silhouette hauteur={300} />}</Carte>
          {d && d.zones.length > 0 && <Zones key={JSON.stringify(d.zones)} r={r} d={d} fige={!actives} faire={faire} />}
          <Entretien r={r} fige={!actives} faire={faire} />
        </div>
      </div>
    </>
  );
}

const Ligne = ({ nom, aide, pour, children }: { nom: string; aide?: ReactNode; pour?: string; children: ReactNode }) => (
  <div className="regle-r"><label htmlFor={pour} className="fort">{nom}</label>{aide && <span className="petit att">{aide}</span>}{children}</div>
);
/** Texte ou nombre gardé au clavier, envoyé en quittant le champ ou à la touche Entrée. */
function Texte({ id, valeur, fige, controle, surChoix }: { id: string; valeur: string; fige: boolean; controle?: (t: string) => boolean; surChoix: (t: string) => void }) {
  const [t, setT] = useState(valeur);
  useEffect(() => setT(valeur), [valeur]);
  const partir = () => { const x = t.trim(); if (!x || x === valeur || (controle && !controle(x))) setT(valeur); else surChoix(x); };
  return <input id={id} className="saisie" value={t} disabled={fige} maxLength={40} autoComplete="off" onChange={(e) => setT(e.target.value)} onBlur={partir} onKeyDown={(e) => { if (e.key === 'Enter') e.currentTarget.blur(); if (e.key === 'Escape') setT(valeur); }} />;
}

function General({ r, registre, adresse, fige, faire }: { r: Radar; registre: Registre; adresse?: string; fige: boolean; faire: Faire }) {
  const [faute, setFaute] = useState<string | null>(null), changer = (corps: Record<string, unknown>, dit: string) => void faire('PUT', '', corps, dit).then(setFaute);
  return (
    <Carte titre="Général">
      <div className="regles-r">
        <Ligne nom="Nom" pour="nom-g"><Texte id="nom-g" valeur={r.nom} fige={fige} surChoix={(nom) => changer({ nom }, 'Nom changé.')} /></Ligne>
        <Ligne nom="Pièce de la maison" pour="lieu-g"><fieldset disabled={fige} className="nu"><ChoixPiece id="lieu-g" r={registre} valeur={r.lieu ?? ''} surChoix={(lieu) => changer({ lieu }, 'Pièce changée.')} /></fieldset></Ligne>
        <Ligne nom="Sens du plan" aide="Pour que le plan se lise comme vous entrez dans la pièce."><div className="ligne"><button type="button" className="btn carre" disabled={fige} aria-label="Tourner le plan vers la gauche" onClick={() => changer({ quarts: quart(r.quarts - 1) }, 'Plan tourné.')}><Icone nom="rotate-ccw" /></button><button type="button" className="btn carre" disabled={fige} aria-label="Tourner le plan vers la droite" onClick={() => changer({ quarts: quart(r.quarts + 1) }, 'Plan tourné.')}><Icone nom="rotate-cw" /></button><div className="vignette-p"><Plan r={r} mini /></div></div></Ligne>
        <Ligne nom="Pièce vide après" aide="Temps sans voir personne avant de dire que la pièce est vide."><Choisir nom="Pièce vide après" valeurs={ABSENCES} actif={String(r.absence_s)} desactive={fige} surChoix={(v) => changer({ absence_s: Number(v) }, 'Délai changé.')} /></Ligne>
        {adresse !== undefined && <Ligne nom="Adresse IP" pour="ip-g" aide="À changer si votre box en a donné une autre à ce radar."><Texte id="ip-g" valeur={adresse} fige={fige} controle={adresseValide} surChoix={(x) => changer({ adresse: x }, 'Adresse changée.')} /></Ligne>}
      </div>
      <Faute texte={faute} />
    </Carte>
  );
}

const chiffres = (pas: number) => (pas % 1 === 0 ? 0 : pas * 10 % 1 === 0 ? 1 : 2);
export const direReglage = (x: Pick<ReglageRadar, 'pas' | 'unite'>, v: number) => `${nombre(v, chiffres(x.pas))}${x.unite ? `\u00a0${x.unite}` : ''}`;
function Mesure({ d, fige, faire }: { d: ReglagesRadar; fige: boolean; faire: Faire }) {
  const un = (x: ReglageRadar) => <UnReglage key={x.cle} x={x} fige={fige} surChoix={(v) => faire('PUT', '/reglages', { [x.cle]: v }, `${x.nom} : ${direReglage(x, v)}.`)} />;
  return <div className="regles-r">{d.reglages.filter((x) => !x.avance).map(un)}<Repli titre="Réglages avancés">{() => <div className="regles-r">{d.reglages.filter((x) => x.avance).map(un)}</div>}</Repli></div>;
}
function UnReglage({ x, fige, surChoix }: { x: ReglageRadar; fige: boolean; surChoix: (v: number) => Promise<string | null> }) {
  const [glisse, setGlisse] = useState<number | null>(null), [voulu, setVoulu] = useState<number | null>(null), [faute, setFaute] = useState<string | null>(null), v = voulu ?? x.valeur;
  // La carte met une seconde ou deux à répondre : la valeur choisie reste à l'écran jusque-là.
  const choisir = (n: number) => { const p = Math.round(n * 100) / 100; if (p === x.valeur) return; setVoulu(p); setFaute(null); void surChoix(p).then((e) => { setFaute(e); if (e) setVoulu(null); }); };
  useEffect(() => setVoulu(null), [x.valeur]);
  return (
    <div className="regle-r">
      <div className="ligne"><span className="fort">{x.nom}</span><span className="pousse tab">{v === null ? '—' : direReglage(x, glisse ?? v)}</span></div>
      <Glisse relatif libelle={x.nom} valeur={v} min={x.min} max={x.max} pas={x.pas} saut={x.pas} grandSaut={x.pas * 5} dire={(n) => direReglage(x, n)} desactive={fige || voulu !== null} surChoix={choisir} surGlisse={setGlisse} />
      <span className="petit att">{x.aide}{x.relu !== null && x.valeur !== null && x.relu !== x.valeur && ` Le radar applique encore ${direReglage(x, x.relu)}.`}</span>
      <Faute texte={faute} />
    </div>
  );
}

const Metre = ({ id, nom, valeur, max, fige, surChoix }: { id: string; nom: string; valeur: number; max: number; fige: boolean; surChoix: (v: number) => void }) => (
  <label className="metre-r" htmlFor={id}><span className="petit att">{nom}</span><span className="ligne"><input id={id} className="saisie tab" type="number" inputMode="decimal" step="0.05" min="0" max={max} value={Number.isFinite(valeur) ? valeur : ''} disabled={fige} onChange={(e) => surChoix(e.target.valueAsNumber)} /><span className="att">m</span></span></label>
);
const POSES = [['plafond', 'Au plafond'], ['mur', 'Au mur']] as const;
function Dimensions({ d, fige, faire }: { d: ReglagesRadar; fige: boolean; faire: Faire }) {
  const [p, setP] = useState<PieceRadar | null>(d.piece), [faute, setFaute] = useState<string | null>(null), [occupe, setOccupe] = useState(false);
  if (!p) return null;
  const change = JSON.stringify(p) !== JSON.stringify(d.piece), poser = (x: Partial<PieceRadar>) => setP({ ...p, ...x });
  const garder = () => { setOccupe(true); void faire('PUT', '/piece', p, 'Dimensions gardées.').then((e) => { setOccupe(false); setFaute(e); }); };
  return (
    <Carte titre="Pièce">
      <p className="petit att" style={{ marginTop: 0 }}>Le radar au plafond est au centre du plan. La carte accepte 5 m de côté et 3 m de haut au plus.</p>
      <Choisir nom="Pose" valeurs={POSES} actif={p.mur ? 'mur' : 'plafond'} desactive={fige} surChoix={(v) => poser({ mur: v === 'mur' })} />
      <div className="metres-r">
        <Metre id="larg" nom="Largeur" valeur={p.largeur_m} max={d.cote_max_m} fige={fige} surChoix={(largeur_m) => poser({ largeur_m })} />
        <Metre id="long" nom="Longueur" valeur={p.longueur_m} max={d.cote_max_m} fige={fige} surChoix={(longueur_m) => poser({ longueur_m })} />
        <Metre id="haut" nom="Hauteur" valeur={p.hauteur_m} max={d.hauteur_max_m} fige={fige} surChoix={(hauteur_m) => poser({ hauteur_m })} />
        {p.mur && <><Metre id="rh" nom="Hauteur du radar" valeur={p.radar_h_m} max={p.hauteur_m} fige={fige} surChoix={(radar_h_m) => poser({ radar_h_m })} /><Metre id="dec" nom="Distance du mur de gauche" valeur={p.decalage_m} max={p.largeur_m} fige={fige} surChoix={(decalage_m) => poser({ decalage_m })} /></>}
      </div>
      <Faute texte={faute} />
      {change && <div className="actions"><button type="button" className="btn plein" disabled={fige || occupe} onClick={garder}>{occupe ? 'Envoi…' : 'Garder ces dimensions'}</button><button type="button" className="btn" onClick={() => { setP(d.piece); setFaute(null); }}>Annuler</button></div>}
    </Carte>
  );
}

function Zones({ r, d, fige, faire }: { r: Radar; d: ReglagesRadar; fige: boolean; faire: Faire }) {
  const [l, setL] = useState<ZoneRadar[]>(d.zones), [i, setI] = useState(() => Math.max(0, d.zones.findIndex((z) => z.active))), [faute, setFaute] = useState<string | null>(null), [occupe, setOccupe] = useState(false), z = l[i], unique = d.genre_zone === 'surveillee';
  const poser = (x: Partial<ZoneRadar>) => setL(l.map((y, k) => (k === i ? { ...y, ...x } : y))), change = JSON.stringify(l) !== JSON.stringify(d.zones), defaut = l.map((x) => defautZone(x, d.genre_zone, r.radar)).find((x) => x !== null) ?? null;
  const allumer = (v: boolean) => { const p = r.piece!, vide = z.u2 - z.u1 < 0.2 || z.v2 - z.v1 < 0.2; poser({ active: v, ...(v && (unique ? { u1: Math.max(0, z.u1), v1: Math.max(0, z.v1), u2: Math.min(p.largeur_m, z.u2), v2: Math.min(p.longueur_m, z.v2) } : vide ? { u1: 0, v1: 0, u2: 1, v2: 1 } : {})) }); };
  const garder = () => { setOccupe(true); void faire('PUT', '/zones', l, unique ? 'Zone gardée.' : 'Zones gardées.').then((e) => { setOccupe(false); setFaute(e); }); };
  return (
    <Carte titre={unique ? NOM_ZONE.surveillee : 'Zones ignorées'}>
      <p className="petit att" style={{ marginTop: 0 }}>{unique ? 'Le radar ne regarde que dans ce rectangle, qui doit l’entourer. Coupée, il regarde toute la pièce.' : 'Le radar ne compte personne dans ces rectangles : un ventilateur, un rideau, un passage voisin.'}</p>
      {!unique && <Choisir nom="Zone" valeurs={l.map((x, k) => [String(k), `${k + 1}${x.active ? ' •' : ''}`] as const)} actif={String(i)} surChoix={(v) => setI(Number(v))} />}
      <div className="ligne" style={{ margin: '12px 0' }}><span className="fort">{unique ? 'Limiter à cette zone' : `Ignorer la zone ${i + 1}`}</span><span className="pousse"><Interrupteur marche={z.active} libelle={unique ? 'Limiter à cette zone' : `Ignorer la zone ${i + 1}`} desactive={fige} surChoix={allumer} /></span></div>
      {z.active && <><Plan r={r} zones={l.filter((x) => x.active)} edition={fige ? undefined : { zone: z, surTrace: poser }} /><p className="petit att">Tracez le rectangle sur le plan, ou donnez ses bords : distance au mur de gauche, puis au mur du haut.</p>
        <div className="metres-r quatre">{([[0, 'Bord gauche'], [2, 'Bord droit'], [1, 'Bord haut'], [3, 'Bord bas']] as const).map(([k, nom]) => <Metre key={k} id={`z-${k}`} nom={nom} valeur={bords(z, r.piece!, r.quarts)[k]} max={5} fige={fige} surChoix={(v) => { if (Number.isFinite(v)) poser(depuisBords(bords(z, r.piece!, r.quarts).map((x, n) => (n === k ? v : x)), r.piece!, r.quarts)); }} />)}</div></>}
      <Faute texte={(change && defaut) || faute} />
      {change && <div className="actions"><button type="button" className="btn plein" disabled={fige || occupe || !!defaut} onClick={garder}>{occupe ? 'Envoi…' : unique ? 'Garder cette zone' : 'Garder ces zones'}</button><button type="button" className="btn" onClick={() => { setL(d.zones); setFaute(null); }}>Annuler</button></div>}
    </Carte>
  );
}

function Entretien({ r, fige, faire }: { r: Radar; fige: boolean; faire: Faire }) {
  const [quoi, setQuoi] = useState<'redemarrer' | 'retirer' | null>(null), [faute, setFaute] = useState<string | null>(null);
  const redemarrer = () => void faire('POST', '/redemarrer', {}, 'Redémarrage demandé.').then(setFaute);
  const retirer = () => void faire('DELETE', '', undefined, 'Radar retiré.').then((e) => { if (e) setFaute(e); else aller('/presence'); });
  return (
    <Carte titre="Entretien">
      <div className="ligne" style={{ flexWrap: 'wrap' }}><button type="button" className="btn" disabled={fige} onClick={() => setQuoi('redemarrer')}><Icone nom="refresh-cw" />Redémarrer la mesure</button><button type="button" className="btn" disabled={fige} onClick={() => setQuoi('retirer')}><Icone nom="x" />Retirer ce radar</button></div>
      <Faute texte={faute} />
      {quoi === 'redemarrer' && <Fenetre titre="Redémarrer la mesure ?" texte="Le radar s’arrête quelques secondes, puis repart avec les mêmes réglages." action="Redémarrer" sinon="Annuler" surAction={redemarrer} surFermeture={() => setQuoi(null)} />}
      {quoi === 'retirer' && <Fenetre danger titre={`Retirer ${r.nom} ?`} texte="Il quitte la maison, avec ses passages enregistrés ici. Rien n’est changé dans le radar : son adresse suffit pour le remettre." action="Retirer" sinon="Garder" surAction={retirer} surFermeture={() => setQuoi(null)} />}
    </Carte>
  );
}
