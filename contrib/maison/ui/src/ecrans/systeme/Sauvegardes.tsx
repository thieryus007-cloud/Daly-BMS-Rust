import { useState } from 'react';
import { Carte } from '../../composants/Carte';
import { Icone } from '../../composants/Icone';
import { Vide } from '../../composants/Vide';
import { useActives, useMaintenant } from '../../crochets';
import { envoyer } from '../../envoi';
import { heure, nombre, octets } from '../../format';
import type { Sauvegarde, Systeme } from '../../types';
import { effacees, place } from './calculs';

/** Copies du Pi5 sur son NVMe : dates, « Sauvegarder maintenant », nombre de copies gardées (ecrans/11-systeme.md § 3). */
export function Sauvegardes({ s }: { s: NonNullable<Systeme['sauvegardes']> }) {
  const occupe = s.liste.some((x) => x.en_cours), p = place(s.liste);
  return (
    <Carte titre="Sauvegardes" ordre={2}>
      {!s.monte ? <Vide icone="cloud-off" texte="Le disque NVMe du Pi5 ne répond pas : aucune sauvegarde possible." /> : (
        <>
          <div className="sauvegardes">{s.liste.map((x) => <Une key={x.cle} x={x} occupe={occupe} />)}</div>
          <p className="petit att" style={{ margin: '16px 0 0' }}>Sur le disque NVMe : {octets(p.prise)} de copies{s.libre_octets !== null && `, ${octets(s.libre_octets)} libres`}. Avec ces nombres, elles prendront environ {octets(p.pleine)}.</p>
        </>
      )}
    </Carte>
  );
}

function Une({ x, occupe }: { x: Sauvegarde; occupe: boolean }) {
  const actives = useActives(), maintenant = useMaintenant(60000), [envoi, setEnvoi] = useState(false), [refus, setRefus] = useState<string | null>(null), [ouvert, setOuvert] = useState(false), fige = actives !== 'oui' || envoi, derniere = x.copies[0], trop = effacees(x);
  const demander = async (methode: 'POST' | 'PUT', corps?: unknown) => { setEnvoi(true); const r = await envoyer(methode, `sauvegardes/${x.cle}`, corps); setRefus(r.erreur); setEnvoi(false); };
  const defaut = refus ?? (x.echec ? `La dernière a échoué : ${x.echec}.` : x.retard && !x.en_cours ? (derniere ? 'Trop ancienne.' : 'Aucune copie pour le moment.') : null), id = `copies-${x.cle}`;
  return (
    <section className="sauvegarde" aria-label={x.nom}>
      <div className="ligne"><div className="col" style={{ gap: 2, minWidth: 0 }}><h3>{x.nom}</h3><span className="petit att">{x.contenu} {x.quand}.</span></div>
        <button type="button" className="btn pousse" disabled={fige || occupe} aria-label={`Sauvegarder maintenant : ${x.nom}`} onClick={() => void demander('POST')}><Icone nom={x.en_cours ? 'refresh-cw' : 'download'} /><span>{x.en_cours ? 'En cours…' : 'Sauvegarder'}</span></button></div>
      <div className="ligne">
        <button type="button" className="derniere" aria-expanded={ouvert} aria-controls={id} disabled={!derniere} onClick={() => setOuvert(!ouvert)}>{derniere ? <><span><span className="petit att">Dernière </span><span className="fort tab">{heure(derniere.ts, maintenant)}</span><span className="att tab"> · {octets(derniere.octets)}</span></span><Icone nom={ouvert ? 'chevron-up' : 'chevron-down'} /></> : <span className="att">Aucune copie</span>}</button>
        <div className="pousse ligne garder" role="group" aria-label={`Copies gardées : ${x.nom}`}><span className="petit att">Garder</span><button type="button" className="btn rond petit-rond" aria-label="Une copie de moins" disabled={fige || x.garder <= 1} onClick={() => void demander('PUT', { garder: x.garder - 1 })}><Icone nom="minus" /></button><span className="fort tab" aria-live="polite">{nombre(x.garder)}</span><button type="button" className="btn rond petit-rond" aria-label="Une copie de plus" disabled={fige || x.garder >= x.max} onClick={() => void demander('PUT', { garder: x.garder + 1 })}><Icone nom="plus" /></button></div>
      </div>
      {defaut && <p className="petit defaut" role="alert">{defaut}</p>}
      {trop > 0 && <p className="petit att">{trop > 1 ? `Les ${nombre(trop)} plus anciennes seront effacées` : 'La plus ancienne sera effacée'} à la prochaine sauvegarde.</p>}
      {ouvert && <ul id={id} className="copies">{x.copies.map((c) => <li key={c.ts} className="ligne petit tab"><span>{heure(c.ts, maintenant)}</span><span className="pousse att">{octets(c.octets)}</span></li>)}</ul>}
    </section>
  );
}
