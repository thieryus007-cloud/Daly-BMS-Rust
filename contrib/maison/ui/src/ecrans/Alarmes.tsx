import { useState, type CSSProperties, type ReactNode } from 'react';
import { Depuis, Durees, GRAVITE, PlusTard, Rate, Traiter, useFigee, Vu } from '../composants/ATraiter';
import { Carte } from '../composants/Carte';
import { Entete } from '../composants/Entete';
import { Icone } from '../composants/Icone';
import { Paires } from '../composants/Listes';
import { Attente, Silhouette } from '../composants/Silhouette';
import { useVersFeuille } from '../composants/Tuile';
import { useActives, useCommande, useMaintenant, useSujet } from '../crochets';
import { duree, heure, minuit, nombre } from '../format';
import { useLecture } from '../lecture';
import { Lien, pageExistante } from '../routes';
import type { Alarme, Evenement } from '../types';
import { idAlarme, phraseAlarmes, ranger, terminees } from './alarmes/calculs';

const PAGES = [['Règles d’alerte', ':8080/dashboard/alerts'], ['Indicateurs', ':8080/dashboard/alerts#indicateurs'], ['Journal complet', ':8080/dashboard/alerts#journal']] as const;

/** `/alarmes` : ce qui ne va pas, depuis quand, et quoi faire (docs/dashboards/ecrans/10-alarmes.md). */
export default function Alarmes() {
  const alarmes = useSujet('alarmes'), traiter = useSujet('synthese')?.a_traiter, maintenant = useMaintenant(60000), [vus, gestes] = useFigee(traiter ?? []);
  const passe = useLecture<Evenement[]>(`evenements?types=alarme_declenchee,alarme_resolue&debut=${minuit(maintenant, -7)}&limite=1000`, 5, (alarmes?.liste.length ?? 0) * 1000 + (alarmes?.resume.a_traiter ?? 0));
  if (!alarmes || !traiter) return <><Entete titre="Alarmes" phrase={<Attente />} /><Silhouette hauteur={300} /></>;
  const { vues, sommeil, masquees } = ranger(alarmes.liste), finies = terminees(passe.donnees ?? [], alarmes.liste), nom = (regle: string) => alarmes.liste.find((a) => a.regle === regle)?.description ?? regle;
  const detail = (id: string) => { const a = alarmes.liste.find((x) => idAlarme(x) === id); return a && <Detail a={a} />; };
  const deux = (a: Alarme) => ({ regle: a.regle, instance: a.instance }), agir = (a: Alarme) => <>{(!a.acquittee || a.fois > 0) && <Vu id={idAlarme(a)} alarme={deux(a)} />}{a.sommeil ? <Reveiller a={a} /> : <PlusTard id={idAlarme(a)} alarme={deux(a)} complet />}</>;
  return (
    <>
      <Entete titre="Alarmes" phrase={phraseAlarmes(traiter, alarmes.liste, passe.donnees ? finies : null, maintenant)} />
      <div className="grille">
        {(vus.length > 0 || vues.length > 0 || sommeil.length > 0 || masquees.length > 0) && (
          <div className="g-7 pile">
            {vus.length > 0 && <Carte titre="À traiter" classe="traiter" ton={GRAVITE[vus[0].gravite][1]} plus={<Revenues n={alarmes.resume.revenues} />}><div {...gestes}>{vus.map((e) => <Traiter key={e.id} e={e} plus={detail(e.id) ?? null} />)}</div></Carte>}
            <Section titre="Actives, déjà vues" liste={vues}>{agir}</Section>
            <Section titre="En sommeil" liste={sommeil} sous={(a) => `jusqu’à ${heure(a.sommeil!.jusqu_ms, maintenant)}${a.sommeil!.motif ? ` · ${a.sommeil!.motif}` : ''}`}>{agir}</Section>
            <Section titre="Couvertes par une autre" liste={masquees} sous={(a) => `couverte par « ${nom(a.masquee_par!)} »`}>{agir}</Section>
          </div>
        )}
        <div className="g-5 pile">
          {(finies.length > 0 || passe.erreur || !passe.donnees) && (
            <Carte titre="Terminées depuis 7 jours">
              {!passe.donnees ? (passe.erreur ? <p className="petit att">{passe.erreur}</p> : <Silhouette hauteur={90} />) : (
                <div className="liste">{finies.slice(0, 20).map((e) => <div key={e.id} className="rang paire"><span>{e.nom}</span><span className="petit att tab">{[e.fois > 1 ? `${e.fois} fois` : e.duree_ms === null ? '' : duree(e.duree_ms), heure(e.ts, maintenant)].filter(Boolean).join(' · ')}</span></div>)}</div>
              )}
            </Carte>
          )}
          <Maintenance silences={alarmes.resume.silences} />
          <div className="liens-diag">{PAGES.map(([texte, a]) => <a key={a} className="lien" href={pageExistante(a)}>{texte}<Icone nom="external-link" /></a>)}</div>
        </div>
      </div>
    </>
  );
}

function Detail({ a }: { a: Alarme }) {
  const vers = useVersFeuille();
  return <div className="deplie"><Paires liste={[['Règle', a.regle], a.sujet ? ['Concerne', a.objet ? <Lien className="lien" vers={vers(a.objet)}>{a.sujet}</Lien> : a.sujet] : null, ['Origine', a.origine], !a.mesure && a.valeur !== null ? ['Valeur', nombre(a.valeur, 2)] : null, a.fois > 1 ? ['Déclenchements pas encore vus', nombre(a.fois)] : null]} /></div>;
}
function Reveiller({ a }: { a: Alarme }) {
  const [c, envoyer] = useCommande(idAlarme(a), 'reveiller');
  return <button type="button" className="btn" disabled={useActives() !== 'oui' || c.etape === 'demande'} onClick={() => envoyer({ silence: a.sommeil!.silence })}>Réveiller</button>;
}
/** Alarmes finies avant qu'on les ait vues : une seule action pour toutes ; les actives restent. */
function Revenues({ n }: { n: number }) {
  const [c, envoyer] = useCommande('alarme', 'acquitter_revenues'), actives = useActives();
  if (n < 2 || actives === 'non') return null;
  return <span className="pousse"><button type="button" className="btn" disabled={actives !== 'oui' || c.etape === 'demande'} onClick={() => envoyer(true)}>J’ai vu les {n} terminées</button><Rate objet="alarme" cle="acquitter_revenues" /></span>;
}

/** Travaux sur un appareil : ses alarmes se taisent, pour une durée et un motif. */
function Maintenance({ silences }: { silences: number }) {
  const packs = useSujet('batteries')?.packs ?? [], actives = useActives(), [c, envoyer] = useCommande('alarme', 'maintenance'), [ouvert, setOuvert] = useState(false), [sur, setSur] = useState(''), [envoyee, setEnvoyee] = useState(false);
  if (actives === 'non') return null;
  const libre = sur === 'autre', cible = sur || (packs[0] ? `bms_id="0x0${packs[0].id}"` : 'autre');
  const partir = (d: FormData) => { envoyer({ filtres: (libre || !packs.length ? String(d.get('filtres')) : cible).split('\n'), duree_s: Number(d.get('duree')), motif: String(d.get('motif')).trim() }); setEnvoyee(true); setOuvert(false); };
  return (
    <Carte titre="Maintenance">
      <div className="col" style={{ gap: 12 }}>
        <span className="petit att">Pendant des travaux, les alarmes d’un appareil se taisent.{silences > 0 && ` ${silences === 1 ? 'Une mise en sommeil dure' : `${silences} mises en sommeil durent`} encore.`}</span>
        {!ouvert ? <div className="actions" style={{ marginTop: 0 }}><button type="button" className="btn" disabled={actives !== 'oui' || c.etape === 'demande'} onClick={() => { setOuvert(true); setEnvoyee(false); }}>Mettre en maintenance</button>{silences > 0 && <a className="lien" href={pageExistante(':8080/dashboard/alerts#routage')}>Les voir ou les lever<Icone nom="external-link" /></a>}</div> : (
          <form className="formulaire" onSubmit={(e) => { e.preventDefault(); partir(new FormData(e.currentTarget)); }}>
            {packs.length > 0 && <><label htmlFor="m-sur">Appareil</label><select id="m-sur" className="saisie" value={cible} onChange={(e) => setSur(e.target.value)}>{packs.map((p) => <option key={p.id} value={`bms_id="0x0${p.id}"`}>Batterie {p.court}</option>)}<option value="autre">Autre, par étiquette</option></select></>}
            {(libre || !packs.length) && <><label htmlFor="m-filtres">Étiquettes, une par ligne</label><textarea id="m-filtres" className="saisie" name="filtres" rows={2} required spellCheck={false} placeholder={'source="tasmota_9"'} /></>}
            <label htmlFor="m-duree">Durée</label><Durees id="m-duree" defaut={14400} />
            <label htmlFor="m-motif">Motif</label><input id="m-motif" className="saisie" name="motif" required maxLength={200} autoComplete="off" placeholder="Remplacement d’une cellule" />
            <button type="submit" className="btn plein">Mettre en maintenance</button><button type="button" className="btn" onClick={() => setOuvert(false)}>Annuler</button>
          </form>
        )}
        {envoyee && c.etape === 'repos' && <p className="fait" role="status"><Icone nom="check" />Maintenance enregistrée.</p>}
        <Rate objet="alarme" cle="maintenance" />
      </div>
    </Carte>
  );
}

function Section({ titre, liste, sous, children }: { titre: string; liste: Alarme[]; sous?: (a: Alarme) => string; children?: (a: Alarme) => ReactNode }) {
  const actives = useActives() !== 'non';
  if (!liste.length) return null;
  return (
    <Carte titre={titre} classe="traiter calme">
      {liste.map((a) => {
        const [icone, couleur, nom] = GRAVITE[a.gravite], id = idAlarme(a);
        return (
          <div key={id} className="item" style={{ '--c': couleur } as CSSProperties}>
            <Icone nom={a.sommeil ? 'bell-off' : icone} />
            <div>
              <div className="fort"><span className="hors-vue">{nom} : </span>{a.description}</div>
              <div className="petit att">{[a.sujet, a.mesure].filter(Boolean).join(' · ')}</div>
              {sous && <div className="petit att">{sous(a)}</div>}
              {actives && children && <div className="actions">{children(a)}</div>}
              <Rate objet={id} cle="sommeil" /><Rate objet={id} cle="reveiller" />
            </div>
            <Depuis ts={a.depuis} />
          </div>
        );
      })}
    </Carte>
  );
}
