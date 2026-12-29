import { useEffect, useLayoutEffect, useMemo, useRef, useState, type CSSProperties, type ReactNode } from 'react';
import { GRAVITE, Traiter } from '../composants/ATraiter';
import { Alerte } from '../composants/Alerte';
import { Icone } from '../composants/Icone';
import { Interrupteur } from '../composants/Interrupteur';
import { useBascule, useVersFeuille } from '../composants/Tuile';
import { direct, useActives, useCommande, useLien, useMaintenant, usePoints, useSujet, useTaille, useValeurs } from '../crochets';
import { jourLong } from '../dates';
import { Coupe } from '../dessins/Coupe';
import { Ruban } from '../dessins/Ruban';
import { eteindre } from '../extinction';
import { hhmm, pourcent, temperature } from '../format';
import { relirePreferences, usePreference } from '../preferences';
import { LUS, permis } from '../presenter';
import { Lien } from '../routes';
import type { ATraiter, Objet, Registre, Synthese } from '../types';
import { dernierGeste, REPOS_MS } from '../veille';
import { cameraEntree } from './cameras/calculs';
import { Vignette } from './cameras/Vignette';
import { avenir, caseDe, decalage, ligneNuit, objetDe, penombre, profil, rechargement, reveil, type Case, type Gardes, type NomProfil, type Profil } from './kiosque/calculs';
import { allumees } from './lumieres/calculs';

const EVEIL_MS = 30000, COUPE_MS = 5000, VIEUX_MS = 120000, RELIRE_MS = 300000, POINT_PX = 105, AUCUN: Gardes = {}, REVEIL = 'reveil-musique-semaine';

/** Écran fixe d'une pièce, vu de loin et sans qu'on le touche ; toujours sombre, sans menu (ecrans/12-kiosque.md). */
export default function Kiosque({ nom }: { nom: NomProfil }) {
  const s = useSujet('synthese'), { valeur } = usePreference<Gardes>('kiosque', AUCUN), p = useMemo(() => profil(valeur, nom), [valeur, nom]), maintenant = useMaintenant(5000), lien = useLien(), [eveil, setEveil] = useState(0);
  useEntretien();
  const coupe = lien === 'direct' ? 0 : maintenant - direct.decalage - direct.depuis, coupee = coupe > COUPE_MS ? `Liaison coupée depuis ${hhmm(maintenant - coupe)}` : null, sombre = penombre(maintenant, p.penombre) && maintenant >= eveil, [x, y] = decalage(maintenant), bouge = { transform: `translate(${x}px, ${y}px)` };
  if (sombre) {
    return (
      <div className={`kiosque penombre p-${nom}`} data-theme="sombre" onClick={() => setEveil(maintenant + EVEIL_MS)}>
        <div className="bouge" style={bouge}><Alerte /><div className="heure tab">{hhmm(maintenant)}</div>{nom !== 'chambre' && <div className="sous">{coupee ?? ligneNuit(nom, s)}</div>}</div>
      </div>
    );
  }
  return (
    <div className={`kiosque p-${nom}${p.commandes ? '' : ' consultation'}${coupe > VIEUX_MS ? ' vieux' : ''}`} data-theme="sombre" onPointerDown={() => { if (eveil) setEveil(maintenant + EVEIL_MS); }}>
      <div className="bouge" style={bouge}>
        <Alerte />
        <Haut nom={nom} s={s} coupee={coupee} />
        <div className="centre">{s && <Centre nom={nom} s={s} p={p} />}</div>
        {s && <Pied s={s} p={p} />}
        <PleinEcran />
      </div>
    </div>
  );
}

/** Préférences relues, page rechargée chaque nuit et à chaque version, écran gardé allumé quand le navigateur le permet (HTTPS). */
function useEntretien() {
  useEffect(() => {
    let cible = rechargement(Date.now() + direct.decalage), verrou: WakeLockSentinel | null = null, fini = false;
    // Jamais sans liaison : une page qui ne se recharge pas laisserait l'écran vide.
    const tour = window.setInterval(() => {
      if (direct.etat !== 'direct' || Date.now() - dernierGeste() < REPOS_MS) return;
      if (direct.versionChangee || Date.now() + direct.decalage >= cible) { cible = Infinity; location.reload(); }
    }, 10000), relire = window.setInterval(() => void relirePreferences(), RELIRE_MS);
    const garder = () => { if (!document.hidden) navigator.wakeLock?.request('screen').then((v) => { if (fini) void v.release(); else verrou = v; }).catch(() => { /* réglage de l'appareil */ }); };
    garder(); document.addEventListener('visibilitychange', garder);
    return () => { fini = true; window.clearInterval(tour); window.clearInterval(relire); document.removeEventListener('visibilitychange', garder); void verrou?.release(); };
  }, []);
}

function Haut({ nom, s, coupee }: { nom: NomProfil; s: Synthese | undefined; coupee: string | null }) {
  const minute = useMaintenant(60000), dehors = s?.dehors.temperature_c ?? null, date = jourLong(minute);
  return (
    <header className="haut">
      <div><div className="heure tab">{hhmm(minute)}</div><div className="sous">{coupee && nom !== 'entree' ? coupee : date}{!coupee && nom === 'salon' && dehors !== null && <span className="dehors-k">{temperature(dehors)} dehors</span>}</div></div>
      {s && nom === 'salon' && <div className="droite"><div className="soc tab">{Math.round(s.energie.soc_pct ?? 0)}<span> %</span></div><div className="sous">{avenir(s.energie, minute)}</div></div>}
      {s && nom === 'entree' && <div className="droite dit"><h1>{s.titre}</h1><p>{coupee ?? s.phrase}</p></div>}
    </header>
  );
}

function Centre({ nom, s, p }: { nom: NomProfil; s: Synthese; p: Profil }) {
  const r = useSujet('registre'), cameras = useSujet('cameras');
  if (nom === 'salon') return <Journee s={s} />;
  if (nom === 'chambre') return <Piece s={s} lieu={p.lieu} r={r} />;
  // Le bandeau du haut dit déjà les alarmes critiques.
  const l = s.a_traiter.filter((e) => e.genre !== 'alarme' || e.gravite !== 'critique');
  if (l.length) return <Points l={l} />;
  const camera = cameraEntree(cameras ?? []);
  if (camera) return <div className="camera-k"><Vignette c={camera} /></div>;
  return r ? <Ajuste max={2.4}><Coupe registre={r} pieces={s.pieces} vue="tout" /></Ajuste> : null;
}
/** Autant de points que la place en laisse lire, trois au plus. */
function Points({ l }: { l: ATraiter[] }) {
  const [boite, { h }] = useTaille<HTMLDivElement>(), n = Math.max(1, Math.min(3, Math.floor(h / POINT_PX)));
  return <div className="points-k" ref={boite}><Ajuste max={2.4}><section className="carte traiter" style={{ '--c': GRAVITE[l[0].gravite][1] } as CSSProperties} aria-label="À traiter">{l.slice(0, n).map((e) => <Traiter key={e.id} e={e} />)}</section></Ajuste></div>;
}
/** Le ruban, à l'échelle de l'écran ; redessiné chaque minute, sans suivre chaque watt. */
function Journee({ s }: { s: Synthese }) {
  const ruban = useSujet('ruban'), minute = useMaintenant(60000), [boite, { l, h }] = useTaille<HTMLDivElement>(), vu = useRef(s.energie);
  // eslint-disable-next-line react-hooks/exhaustive-deps -- une fois par minute
  const energie = useMemo(() => (vu.current = s.energie), [minute]), e = Math.max(0.6, Math.min(3.4, h / 255, l / 560)), hauteur = Math.min(430, Math.floor(h / e) - 26);
  return <div className="journee" ref={boite}>{ruban && h > 0 && <div style={{ width: l / e, transform: `scale(${e})`, flex: 'none' }}><Ruban r={ruban} energie={energie} periode="jour" hauteur={Math.max(200, hauteur)} /></div>}</div>;
}
function Piece({ s, lieu, r }: { s: Synthese; lieu: string | null; r: Registre | undefined }) {
  const p = lieu ? s.pieces[lieu] : undefined, automatismes = useSujet('automatismes'), minute = useMaintenant(60000), sonne = reveil(automatismes?.find((a) => a.id === REVEIL)?.prochain, minute), zone = r?.zones.find((z) => z.id === lieu);
  return (
    <div className="piece-k">
      <div className="soc tab">{temperature(p?.temperature_c)}</div>
      <div className="sous">{[zone?.court, p && p.humidite_pct !== null && `${pourcent(p.humidite_pct)} d’humidité`].filter(Boolean).join(' · ')}</div>
      {sonne && <div className="sous ligne"><Icone nom="bell" />{sonne}</div>}
    </div>
  );
}
/** Réduit ou agrandit son contenu pour qu'il tienne dans la place, sans jamais défiler. */
function Ajuste({ max, children }: { max: number; children: ReactNode }) {
  const [boite, { l, h }] = useTaille<HTMLDivElement>(), dedans = useRef<HTMLDivElement>(null), vu = useRef('');
  useLayoutEffect(() => {
    const d = dedans.current;
    if (!d || !l || !h || vu.current === `${l} ${h} ${d.offsetHeight}`) return;
    for (let e = max; e >= 0.4; e -= 0.05) { d.style.width = `${(l - 2) / e}px`; d.style.transform = `scale(${e})`; if (l / e >= 560 && d.offsetHeight * e <= h) break; }
    vu.current = `${l} ${h} ${d.offsetHeight}`;
  });
  return <div className="ajuste" ref={boite}><div ref={dedans}>{children}</div></div>;
}

function Pied({ s, p }: { s: Synthese; p: Profil }) {
  const r = useSujet('registre'), acces = useSujet('acces'), maintenant = useMaintenant(10000), actives = useActives();
  const ids = useMemo(() => (r ? [...p.pied.flatMap((q) => { const o = objetDe(q, r, p.lieu); return o ? LUS[o.genre].map((c) => `${o.id}/${c}`) : []; }), ...(p.pied.includes('lumieres') ? r.objets.filter((o) => o.genre === 'lampe').map((o) => `${o.id}/on`) : [])] : []), [r, p.pied, p.lieu]);
  const lire = useValeurs(ids);
  if (!r) return null;
  const l = p.pied.includes('lumieres') ? allumees(r, lire) : [], c = { s, r, acces, lire, allumees: l.length, lieu: p.lieu, maintenant };
  return <div className="pied">{p.pied.map((q) => { const x = caseDe(q, c); return x && <UneCase key={q} x={x} ouvre={p.commandes} action={p.commandes && actives !== 'non' && (x.geste === 'eteindre' ? <button type="button" className="btn" disabled={actives !== 'oui'} onClick={() => void eteindre(l)}>Tout éteindre</button> : x.geste === 'interrupteur' && x.objet && <Allumer o={x.objet} />)} />; })}</div>;
}
function UneCase({ x, ouvre, action }: { x: Case; ouvre: boolean; action: ReactNode }) {
  const feuille = useVersFeuille(), vers = x.objet ? feuille(x.objet.id) : x.vers;
  return (
    <div className={x.marche ? 'case marche' : 'case'} style={{ '--c': `var(${x.couleur})` } as CSSProperties}>
      <span className="n"><Icone nom={x.icone} />{ouvre && vers ? <Lien className="etire" vers={vers}>{x.nom}</Lien> : x.nom}</span>
      <span className="v tab">{x.valeur}</span>
      {action || (x.sous && <span className="d">{x.sous}</span>)}
    </div>
  );
}
function Allumer({ o }: { o: Objet }) {
  const lire = usePoints(o.id, LUS[o.genre]), actives = useActives(), [marche] = useCommande(o.id, 'on'), [niveau] = useCommande(o.id, 'brightness_pct'), a = permis(o, lire, { actives, marche, niveau }), { basculer, fenetre } = useBascule(o, null);
  return a && <><Interrupteur marche={a.marche} libelle={o.court} desactive={a.desactive} surChoix={basculer} />{fenetre}</>;
}

/** Le plein écran demande un geste : le bouton reste tant que la page n'y est pas. */
function PleinEcran() {
  const plein = () => !document.fullscreenEnabled || !!document.fullscreenElement || window.matchMedia('(display-mode: fullscreen), (display-mode: standalone)').matches, [y, setY] = useState(plein);
  useEffect(() => { const f = () => setY(plein()); document.addEventListener('fullscreenchange', f); return () => document.removeEventListener('fullscreenchange', f); }, []);
  return y ? null : <button type="button" className="plein-ecran" onClick={() => void document.documentElement.requestFullscreen().catch(() => { /* refusé par le navigateur */ })}><Icone nom="monitor" />Plein écran</button>;
}
