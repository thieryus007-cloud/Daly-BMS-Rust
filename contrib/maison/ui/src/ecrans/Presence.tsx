import { useEffect, useState } from 'react';
import { Carte } from '../composants/Carte';
import { Entete } from '../composants/Entete';
import { Icone } from '../composants/Icone';
import { Interrupteur } from '../composants/Interrupteur';
import { Paires } from '../composants/Listes';
import { Onglets } from '../composants/Onglets';
import { Segments, useChoix } from '../composants/Segments';
import { Attente, Silhouette } from '../composants/Silhouette';
import { Vers } from '../composants/Vers';
import { Vide } from '../composants/Vide';
import { useActives, useMaintenant, useSujet } from '../crochets';
import { age, duree, heure, nombre } from '../format';
import { useLecture } from '../lecture';
import { lieuDit } from '../recherche';
import { Lien, useRoute } from '../routes';
import type { Radar, Registre } from '../types';
import { Passe } from './appareil/Communs';
import { Ajouter } from './presence/Ajouter';
import { direCible, direTemps, etatRadar, phraseRadar, phraseTous, porteeEntiere, signal, type CartePositions } from './presence/calculs';
import { Plan } from './presence/Plan';
import { objetRadar } from './presence/RadarDe';
import { Reglages } from './presence/Reglages';
import { Volume } from './presence/Volume';

/** `/presence` : tous les radars ; `/presence/<id>` : une pièce en direct, ses passages, ses réglages (ecrans/15-presence.md). */
export default function Presence() {
  const { chemin } = useRoute(), [, , id, onglet] = chemin.split('/'), l = useSujet('radars'), registre = useSujet('registre');
  if (!l || !registre) return <><Entete titre="Présence" phrase={<Attente />} /><Silhouette hauteur={420} /></>;
  if (!id) return <Tous l={l} registre={registre} />;
  const r = l.find((x) => x.id === id);
  return r ? <UnRadar key={r.id} r={r} registre={registre} onglet={onglet} /> : <Entete titre="Ce radar n’est plus là." phrase={<Lien vers="/presence">Voir tous les radars</Lien>} />;
}

const lieuDe = (r: Radar, registre: Registre) => (r.lieu ? lieuDit({ lieu: r.lieu } as Parameters<typeof lieuDit>[0], registre) : 'Pièce à choisir');

function Tous({ l, registre }: { l: Radar[]; registre: Registre }) {
  const [ajout, setAjout] = useState(false), actives = useActives(), maintenant = useMaintenant(10000);
  const bouton = <button type="button" className="btn plein" disabled={actives !== 'oui'} title={actives === 'non' ? 'Les commandes ne sont pas en service' : undefined} onClick={() => setAjout(true)}><Icone nom="plus" />Ajouter un radar</button>;
  return (
    <>
      <Entete titre="Présence" phrase={phraseTous(l)} droite={l.length > 0 && bouton} />
      {l.length ? (
        <div className="radars">
          {l.map((r) => (
            <section key={r.id} className={`carte radar-c${r.presence ? ' occupee' : ''}`}>
              <Plan r={r} mini />
              <div className="col" style={{ gap: 0 }}><Vers className="fort etire" vers={`/presence/${r.id}`}>{r.nom}</Vers><span className="petit att">{lieuDe(r, registre)}</span></div>
              <span className={`etat-r${r.etat === 'muet' || r.etat === 'fige' ? ' att' : ''}`}>{etatRadar(r, maintenant)}</span>
            </section>
          ))}
        </div>
      ) : <Carte><Vide icone="radar" texte="Un radar dit combien de personnes sont dans une pièce, et où. Donnez l’adresse IP d’un HLK-LD6001A ou d’un HLK-LD6001B : le reste est lu dans l’appareil." action={bouton} /></Carte>}
      {ajout && <Ajouter fermer={() => setAjout(false)} />}
    </>
  );
}

const ONGLETS = [['', 'Direct'], ['/passages', 'Passages'], ['/reglages', 'Réglages']] as const;
function UnRadar({ r, registre, onglet = '' }: { r: Radar; registre: Registre; onglet?: string }) {
  const maintenant = useMaintenant(10000), base = `/presence/${r.id}`, actif = ONGLETS.some(([o]) => o === `/${onglet}`) ? `/${onglet}` : '';
  useEffect(() => { document.title = `${r.nom} · Maison`; }, [r.nom]);
  return (
    <>
      <Entete surtitre={<><Lien vers="/presence" className="att">Présence</Lien> · {lieuDe(r, registre)}</>} titre={r.nom} phrase={phraseRadar(r, maintenant)} />
      <Onglets liste={ONGLETS.map(([o, t]) => [base + o, t] as const)} actif={base + actif} libelle="Parties" />
      {actif === '/reglages' ? <Reglages r={r} registre={registre} /> : actif === '/passages' ? <Passages r={r} /> : <Direct r={r} />}
    </>
  );
}

const VUES = [['plan', 'Plan'], ['volume', 'Volume']] as const, VISIBLES = [['non', ''], ['oui', '']] as const;
function Direct({ r }: { r: Radar }) {
  const [vue, setVue] = useChoix('maison.radar.vue', VUES), [nuage, setNuage] = useChoix('maison.radar.nuage', VISIBLES), maintenant = useMaintenant(10000);
  const { donnees: n } = useLecture<{ points: [number, number, number, number][] }>(nuage === 'oui' && r.etat === 'direct' ? `radars/${r.id}/points` : null, 1 / 60), points = nuage === 'oui' ? n?.points : undefined, dehors = r.cibles.filter((c) => !c.dedans).length, s = r.sante;
  return (
    <div className="grille fusion">
      <div className="g-8 pile">
        <Carte titre="En direct" ordre={1} plus={<Segments classe="pousse" libelle="Vue" valeurs={VUES} actif={vue} surChoix={setVue} />}>
          {vue === 'plan' ? <Plan r={r} points={points} /> : <Volume r={r} points={points} />}
          <div className="ligne pied-r"><span className="petit att">{[vue === 'volume' ? 'Glissez pour tourner la pièce.' : porteeEntiere(r) ? 'La portée du radar couvre toute la pièce.' : 'Cercle pointillé : portée du radar.', vue === 'plan' && r.zones.length ? 'Hachuré : ignoré.' : ''].filter(Boolean).join(' ')}</span><span className="ligne pousse"><span className="petit">Points mesurés</span><Interrupteur marche={nuage === 'oui'} libelle="Points mesurés" surChoix={(v) => setNuage(v ? 'oui' : 'non')} /></span></div>
        </Carte>
      </div>
      <div className="g-4 pile">
        <Carte titre="Qui est là" ordre={2}>
          {r.etat === 'muet' || r.etat === 'fige' ? <Vide icone="cloud-off" texte="Rien à dire tant que le radar ne répond pas." /> : !r.cibles.length ? <Vide texte={r.presence ? 'Personne de visible à l’instant. La pièce sera dite vide si cela dure.' : 'Personne.'} />
            : <div className="liste gens-r">{r.cibles.map((c, i) => <div key={c.id} className={`rang${c.dedans ? '' : ' att'}`}><span className="numero">{i + 1}</span><span className="col" style={{ gap: 0 }}><span>{direCible(c, r)}</span>{c.dedans && <span className="petit att tab">hauteur mesurée {nombre(Math.max(0, c.h), 1)} m</span>}</span></div>)}</div>}
          {dehors > 0 && <p className="petit att">Le radar voit aussi à travers les cloisons : ce qui est derrière un mur n’est pas compté.</p>}
        </Carte>
        <Carte titre="Le radar" ordre={3}>
          <Paires liste={[['Modèle', r.modele], r.portee_m === null ? null : ['Portée', `${nombre(r.portee_m, 1)} m`], ['Signal Wi-Fi', s.rssi_dbm === null || r.etat === 'muet' ? '—' : `${signal(s.rssi_dbm)} (${nombre(s.rssi_dbm)} dBm)`], ['Mesures', r.etat === 'direct' && s.trames_s !== null ? `${nombre(s.trames_s)} par seconde` : '—'], ['Allumé', s.allume_ts ? age(s.allume_ts, maintenant) : '—'], s.recuperations ? ['Relances de la mesure', nombre(s.recuperations)] : null, s.version ? ['Version', s.version] : null]} />
        </Carte>
      </div>
    </div>
  );
}

const DUREES = [['24', '24 h'], ['168', '7 jours'], ['720', '30 jours']] as const;
const passages = (ms: number, fois: number) => (fois ? `${fois} passage${fois > 1 ? 's' : ''}, ${duree(ms)} de présence en tout.` : 'Aucun passage sur cette période.');
function Passages({ r }: { r: Radar }) {
  const [heures, setHeures] = useChoix('maison.radar.duree', DUREES), { donnees: d, erreur } = useLecture<CartePositions>(`radars/${r.id}/carte?heures=${heures}`, 1), maintenant = useMaintenant(60000);
  const total = d?.carres.reduce((s, c) => s + c[2], 0) ?? 0, max = Math.max(0, ...(d?.carres.map((c) => c[2]) ?? []));
  return (
    <div className="grille fusion">
      <div className="g-7 pile">
        <Carte titre="Où l’on se tient" plus={<Segments classe="pousse" libelle="Durée" valeurs={DUREES} actif={heures} surChoix={setHeures} />}>
          {!d ? (erreur ? <Vide icone="cloud-off" texte={erreur} /> : <Silhouette hauteur={420} />) : <><Plan r={r} positions={d} />
            <div className="ligne pied-r petit att">{total ? <><span>Peu</span><span className="echelle-r" aria-hidden="true" /><span>{direTemps(max)}</span><span className="pousse">{direTemps(total)} mesurées en tout</span></> : 'Personne n’a encore été vu sur cette période.'}</div>
            {d.premier_ts && d.premier_ts > maintenant - Number(heures) * 3600000 && <p className="petit att">Relevé commencé {heure(d.premier_ts, maintenant)}. Il garde trente jours, sur le Pi5 seulement.</p>}</>}
        </Carte>
      </div>
      <div className="g-5 pile"><Carte><Passe point={`${objetRadar(r.id)}/occupied`} dire={passages} lueur="var(--m-solaire)" /></Carte></div>
    </div>
  );
}
