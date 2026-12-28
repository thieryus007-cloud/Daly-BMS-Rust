import { useEffect, useMemo, useRef, useState } from 'react';
import { commandes, useActives, useCommande, useSujet } from '../crochets';
import { choix, direValeur, incoherence } from '../ecrans/confort/reglages';
import { useLecture } from '../lecture';
import { pageExistante, remplacer, useRoute } from '../routes';
import type { Reglage } from '../types';
import { Choisir } from './Choisir';
import { Feuille } from './Feuille';
import { Glisse } from './Glisse';
import { Icone } from './Icone';
import { Interrupteur } from './Interrupteur';
import { Silhouette } from './Silhouette';
import { Vide } from './Vide';

const TITRES: Record<string, string> = { 'chauffe-eau-programme': 'Eau chaude', 'toshiba-reglages-programme': 'Climatiseurs', 'bouilloire-programme': 'Bouilloire', 'lave-linge-programme': 'Lave-linge' };
const nomCourt = (n: string) => n.split(' : ')[0].split(' (')[0].trim();
type Avertir = (bloc: string, a: { phrase: string; echanger?: () => void } | null) => void;

/** Réglages d'un programme, ouverts par l'adresse (`?reglages=`) sur n'importe quel écran. Les valeurs sont celles de la
 *  page Automatismes : elles sont relues après chaque changement (ecrans/09-automatismes.md § 4). */
export default function FeuilleReglages({ id }: { id: string }) {
  const { chemin, parametres } = useRoute(), a = useSujet('automatismes')?.find((x) => x.id === id), actives = useActives(), [tour, setTour] = useState(0), { donnees: lus, erreur } = useLecture<Reglage[]>(`automatismes/${encodeURIComponent(id)}/reglages`, 1, tour);
  // Entre la confirmation et la relecture, la valeur envoyée reste à l'écran.
  const [poses, setPoses] = useState<Record<string, Reglage['valeur']>>({}), l = useMemo(() => lus?.map((r) => ({ ...r, valeur: poses[r.bloc] ?? r.valeur })), [lus, poses]), depart = useRef<Map<string, Reglage['valeur']> | null>(null), [avis, setAvis] = useState<{ bloc: string; phrase: string; echanger?: () => void } | null>(null);
  useEffect(() => { if (lus) { depart.current ??= new Map(lus.map((r) => [r.bloc, r.valeur])); setPoses({}); } }, [lus]);
  const fermer = () => { const q = new URLSearchParams(parametres); q.delete('reglages'); const s = q.toString(); remplacer(chemin + (s ? `?${s}` : '')); };
  const objet = `automatisme:${id}`, avertir: Avertir = (bloc, x) => setAvis(x && { bloc, ...x });
  const envoyer = (r: Reglage, v: Reglage['valeur']) => { const cle = `consigne:${r.bloc}`; void commandes.envoyer(objet, cle, v); void commandes.finie(objet, cle).then((fait) => { if (fait) setPoses((p) => ({ ...p, [r.bloc]: v })); setTour((t) => t + 1); }); };
  const choisir = (r: Reglage, v: Reglage['valeur']) => {
    if (!l || v === r.valeur) { avertir(r.bloc, null); return; }
    const x = incoherence(l, r, v), ancienne = r.valeur;
    avertir(r.bloc, x && { phrase: x.phrase, ...(x.avec && { echanger: () => { avertir(r.bloc, null); envoyer(r, v); envoyer(x.avec!, ancienne); } }) });
    if (!x) envoyer(r, v);
  };
  return (
    <Feuille icone="workflow" titre={TITRES[id] ?? (a ? nomCourt(a.nom) : 'Réglages')} sous="Réglages de l’automatisme" surFermeture={fermer}>
      {a && a.etat !== 'actif' && <div className="note"><Icone nom="info" /><span>Cet automatisme n’est pas en service : ces réglages ne changent rien pour l’instant.</span></div>}
      {!l ? (erreur ? <Vide icone="cloud-off" texte={erreur} /> : <Silhouette hauteur={360} />) : !l.length ? <Vide texte="Ce programme n’a aucun réglage." /> : (
        <div className="col" style={{ gap: 22 }}>{l.map((r) => <UnReglage key={r.bloc} objet={objet} r={r} avant={depart.current?.get(r.bloc)} fige={actives !== 'oui'} avis={avis?.bloc === r.bloc ? avis : null} surChoix={(v) => choisir(r, v)} />)}</div>
      )}
      <p className="petit att" style={{ margin: 0 }}>{actives === 'non' ? 'Les commandes ne sont pas encore en service sur ces écrans.' : 'Chaque changement est appliqué tout de suite et gardé dans l’historique de la page Automatismes.'}</p>
      <a className="lien" href={pageExistante(`:8092/programmes?id=${encodeURIComponent(id)}`)}>Ouvrir le programme<Icone nom="external-link" /></a>
    </Feuille>
  );
}

function UnReglage({ objet, r, avant, fige, avis, surChoix }: { objet: string; r: Reglage; avant: Reglage['valeur'] | undefined; fige: boolean; avis: { phrase: string; echanger?: () => void } | null; surChoix: (v: Reglage['valeur']) => void }) {
  const [c] = useCommande(objet, `consigne:${r.bloc}`), [glisse, setGlisse] = useState<number | null>(null), v = c.etape === 'demande' ? (c.voulu as Reglage['valeur']) : r.valeur, valeurs = choix(r), pas = r.pas || 1;
  const change = avant !== undefined && avant !== v && c.etape !== 'demande';
  return (
    <div className="col" style={{ gap: 8 }}>
      <div className="ligne petit"><span className="fort">{r.libelle}</span>{r.genre === 'case' ? <span className="pousse"><Interrupteur marche={v === true} libelle={r.libelle} desactive={fige} surChoix={surChoix} /></span> : !valeurs && <span className="pousse tab">{direValeur(r, glisse ?? v)}</span>}</div>
      {valeurs ? <Choisir nom={r.libelle} valeurs={valeurs.map((x) => [String(x), String(x)] as const)} actif={String(v)} desactive={fige} surChoix={(x) => surChoix(Number(x))} />
        : r.genre === 'curseur' && <Glisse relatif libelle={r.libelle} valeur={Number(v)} min={r.min ?? 0} max={r.max ?? 100} pas={pas} saut={pas} grandSaut={pas * 5} dire={(x) => direValeur(r, x)} desactive={fige} surChoix={surChoix} surGlisse={setGlisse} />}
      {avis && <div className="note" role="alert"><Icone nom="info" /><span>{avis.phrase}</span>{avis.echanger && <button type="button" className="btn pousse" onClick={avis.echanger}>Échanger</button>}</div>}
      {c.etape === 'echec' && <div className="echec-ligne" role="alert"><Icone nom="triangle-alert" /><span>{c.message}</span></div>}
      {change && <div className="ligne petit att"><span>Avant : {direValeur(r, avant)}</span><button type="button" className="lien" disabled={fige} onClick={() => surChoix(avant)}>Rétablir</button></div>}
    </div>
  );
}
