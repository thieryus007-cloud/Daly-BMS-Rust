import { useState } from 'react';
import { Carte } from '../../composants/Carte';
import { Fenetre } from '../../composants/Fenetre';
import { Icone } from '../../composants/Icone';
import { Vide } from '../../composants/Vide';
import { useActives, useMaintenant } from '../../crochets';
import { envoyer } from '../../envoi';
import { heure, nombre } from '../../format';
import { useLecture } from '../../lecture';
import type { AccesReseau, AppareilReseau } from '../../types';
import { etatReseau, perdants } from './calculs';

/** Qui peut ouvrir une connexion vers le Pi5 : appareils vus, connus, et fermeture à l'essai (ecrans/11-systeme.md § 4). */
export function Reseau({ r }: { r: AccesReseau }) {
  const maintenant = useMaintenant(10000), { donnees: moi } = useLecture<{ id: string | null; garde: boolean }>('reseau/moi', 1, r.appareils.length + r.appareils.filter((a) => a.connu).length * 1000), [refus, setRefus] = useState<string | null>(null), [envoi, setEnvoi] = useState(false), [demande, setDemande] = useState(false), [tous, setTous] = useState(false);
  const fige = useActives() !== 'oui' || envoi, connus = r.appareils.filter((a) => a.connu), autres = r.appareils.filter((a) => !a.connu);
  const partir = async (methode: 'POST' | 'PUT', chemin: string, corps: unknown) => { setEnvoi(true); setRefus((await envoyer(methode, `reseau/${chemin}`, corps)).erreur); setEnvoi(false); };
  const mode = (m: string) => void partir('POST', 'mode', { mode: m }), noter = (id: string, corps: unknown) => partir('PUT', `appareils/${id}`, corps);
  const ligne = (a: AppareilReseau) => <Un key={a.id} a={a} moi={moi?.id === a.id} fige={fige} maintenant={maintenant} noter={noter} />;
  return (
    <Carte titre="Appareils du réseau" ordre={3}>
      {!r.marche ? <Vide icone="cloud-off" texte="Le relevé des appareils ne répond pas. L’accès reste comme il était." /> : (
        <div className="reseau">
          <p>{etatReseau(r, maintenant)}</p>
          <div className="actions">
            {!r.ferme && <button type="button" className="btn plein" disabled={fige || r.attend || !connus.length || !moi?.garde} onClick={() => setDemande(true)}>Réserver aux appareils connus</button>}
            {r.ferme && r.jusqua_ts !== null && <button type="button" className="btn plein" disabled={fige} onClick={() => mode('ferme')}>Tout marche : garder</button>}
            {r.ferme && <button type="button" className="btn" disabled={fige || r.attend} onClick={() => mode('observation')}>Rouvrir à tous</button>}
          </div>
          {!r.ferme && moi && !moi.garde && <p className="petit att">Marquez d’abord comme connu l’appareil que vous utilisez{moi.id ? ' : il est signalé ci-dessous' : ''}.</p>}
          {(refus ?? r.erreur) && <p className="petit defaut" role="alert">{refus ?? r.erreur}</p>}
          <h3>À reconnaître{autres.length > 0 && ` (${nombre(autres.length)})`}</h3>
          {autres.length ? <div className="liste">{autres.map(ligne)}</div> : <p className="petit att">Aucun : tous les appareils vus sont connus.</p>}
          {connus.length > 0 && <><button type="button" className="derniere" aria-expanded={tous} onClick={() => setTous(!tous)}><span className="fort">Connus ({nombre(connus.length)})</span><Icone nom={tous ? 'chevron-up' : 'chevron-down'} /></button>{tous && <div className="liste">{connus.map(ligne)}</div>}</>}
        </div>
      )}
      {demande && <Fenetre titre="Réserver le Pi5 aux appareils connus ?" texte={`${perdants(r, maintenant)} C’est un essai de dix minutes : sans votre confirmation, tout se rouvre. L’accès de loin par Tailscale ne change pas.`} action="Fermer à l’essai" sinon="Annuler" surAction={() => mode('essai')} surFermeture={() => setDemande(false)} />}
    </Carte>
  );
}

function Un({ a, moi, fige, maintenant, noter }: { a: AppareilReseau; moi: boolean; fige: boolean; maintenant: number; noter: (id: string, corps: unknown) => Promise<void> }) {
  const [nomme, setNomme] = useState(false);
  if (nomme) {
    return (
      <form className="rang nommer" onSubmit={(e) => { e.preventDefault(); void noter(a.id, { nom: String(new FormData(e.currentTarget).get('nom')) }); setNomme(false); }}>
        <input className="saisie" name="nom" aria-label={`Nom de ${a.nom}`} maxLength={40} autoComplete="off" autoFocus defaultValue={a.nomme ? a.nom : ''} placeholder="Par exemple « iPad du salon »" />
        <button type="submit" className="btn plein">Garder</button><button type="button" className="btn" onClick={() => setNomme(false)}>Annuler</button>
      </form>
    );
  }
  return (
    <div className="rang appareil-reseau">
      <span className="col" style={{ gap: 2, minWidth: 0 }}>
        <span><span className="fort">{a.nom}</span>{moi && <span className="petit att"> · cet appareil</span>}</span>
        <span className="petit att">{[a.adresse, a.services.join(', ')].filter(Boolean).join(' · ')}</span>
        <span className={a.refuse_ts !== null && !a.connu ? 'petit defaut' : 'petit att tab'}>{a.refuse_ts !== null && !a.connu ? `Refusé ${heure(a.refuse_ts, maintenant)}` : `Vu ${heure(a.dernier_ts, maintenant)}`}</span>
      </span>
      <span className="ligne pousse" style={{ gap: 8 }}>
        <button type="button" className="btn nu" disabled={fige} aria-label={`Nommer ${a.nom}`} onClick={() => setNomme(true)}><Icone nom="pencil" /></button>
        <button type="button" className="btn" disabled={fige} aria-label={a.connu ? `Retirer ${a.nom}` : `${a.nom} est connu`} onClick={() => void noter(a.id, { connu: !a.connu })}>{a.connu ? 'Retirer' : 'Connu'}</button>
      </span>
    </div>
  );
}
