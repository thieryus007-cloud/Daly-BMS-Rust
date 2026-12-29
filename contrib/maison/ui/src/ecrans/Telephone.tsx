import { useCallback, useEffect, useState, type ReactNode } from 'react';
import { Carte } from '../composants/Carte';
import { Entete } from '../composants/Entete';
import { Icone } from '../composants/Icone';
import { Segments } from '../composants/Segments';
import { Silhouette } from '../composants/Silhouette';
import { dateLongue, jourDe } from '../dates';
import { CERTIFICAT, etatAvis, GENRES, genreDe, INSTALLER, RAISON, type Genre } from './telephone/calculs';
import { abonner, essayer, lister, possible, retirer, retrouver, type Abonnes } from './telephone/notifications';

interface Https { port: number | null; expire?: string | null; simple: number }
const installee = () => matchMedia('(display-mode: standalone)').matches || (navigator as { standalone?: boolean }).standalone === true;

function Fait({ children }: { children: ReactNode }) { return <p className="fait"><Icone nom="check" />{children}</p>; }
function Etapes({ l }: { l: string[] }) { return <ol className="etapes-k">{l.map((t) => <li key={t}>{t}</li>)}</ol>; }

/** Installer Maison sur un téléphone, et y recevoir les alarmes critiques (ecrans/13-plus-recherche-telephone.md § 5). */
export default function Telephone() {
  const [genre, setGenre] = useState<Genre>(() => genreDe(navigator.userAgent, navigator.maxTouchPoints)), [https, setHttps] = useState<Https | null | 'muet'>(null);
  useEffect(() => { fetch('/api/v1/maison/https').then((r) => (r.ok ? r.json() : Promise.reject())).then(setHttps).catch(() => setHttps('muet')); }, []);
  return (
    <>
      <Entete titre="Téléphone" phrase="Une icône sur l’écran d’accueil, et les alarmes critiques en notification." />
      <div style={{ marginBottom: 20 }}><Segments libelle="Appareil" valeurs={GENRES} actif={genre} surChoix={setGenre} /></div>
      <div className="grille tel">
        <div className="g-4"><Carte titre="1. Adresse sécurisée">{https === null ? <Silhouette hauteur={180} /> : https === 'muet' ? <p className="att">Le service ne répond pas.</p> : <Adresse h={https} genre={genre} />}</Carte></div>
        <div className="g-4"><Carte titre="2. Application">
          <div className="col" style={{ gap: 14 }}>
            {installee() ? <Fait>Maison est installée sur cet appareil.</Fait> : <p>{INSTALLER[genre]}</p>}
            <span className="petit att">{isSecureContext ? 'Si le Pi5 s’arrête, elle le dit et revient seule dès qu’il répond.' : 'À faire depuis l’adresse sécurisée. Depuis celle-ci, l’icône s’ajoute aussi, mais sans notifications.'}</span>
          </div>
        </Carte></div>
        <div className="g-4"><Carte titre="3. Notifications"><Avis /></Carte></div>
      </div>
    </>
  );
}

function Adresse({ h, genre }: { h: Https; genre: Genre }) {
  const fin = jourDe(h.expire ?? null);
  if (!h.port) return <p className="att">Elle n’est pas en service.</p>;
  if (location.protocol === 'https:') return <div className="col" style={{ gap: 14 }}><Fait>Cet appareil l’utilise.</Fait>{fin && <span className="petit att">Certificat valable jusqu’au {dateLongue(fin)}.</span>}<span className="petit att">Sur un autre appareil, commencer par http://{location.hostname}:{h.simple}/telephone.</span></div>;
  return (
    <div className="col" style={{ gap: 14 }}>
      <Etapes l={CERTIFICAT[genre]} />
      <a className="btn" href="/maison.crt"><Icone nom="download" />Télécharger le certificat</a>
      <a className="btn" href={`https://${location.hostname}:${h.port}/telephone`}><Icone nom="lock" />Ouvrir l’adresse sécurisée</a>
      <span className="petit att">Ce certificat ne vaut que pour le Pi5 de la maison. Il ne contient aucune clé.</span>
    </div>
  );
}

function Avis() {
  const [l, setL] = useState<Abonnes | null>(null), [ici, setIci] = useState<string | null>(null), [dit, setDit] = useState<{ texte: string; faute?: boolean } | null>(null), [occupe, setOccupe] = useState(true);
  const faire = useCallback(async (f: () => Promise<string | void>) => {
    setOccupe(true); setDit(null);
    try { const t = await f(); setL(await lister()); if (t) setDit({ texte: t }); } catch (e) { setDit({ texte: (e as Error).message, faute: true }); }
    setOccupe(false);
  }, []);
  useEffect(() => { void faire(async () => setIci(await retrouver().catch(() => null))); }, [faire]);
  if (!l) return dit ? <p className="defaut">{dit.texte}</p> : <Silhouette hauteur={140} />;
  const abonne = l.appareils.some((a) => a.id === ici);
  const e = etatAvis({ sur: isSecureContext, possible: possible(), genre: genreDe(navigator.userAgent, navigator.maxTouchPoints), installee: installee(), permission: 'Notification' in window ? Notification.permission : 'default', abonne });
  return (
    <div className="col" style={{ gap: 14 }}>
      {!l.cle ? <p className="att">Elles ne sont pas en service.</p>
        : e === 'oui' ? <><Fait>Cet appareil est prévenu.</Fait><button type="button" className="btn" disabled={occupe} onClick={() => faire(async () => { await essayer(ici!); return 'Essai envoyé : il arrive en quelques secondes.'; })}><Icone nom="bell" />Envoyer un essai</button></>
        : e === 'non' ? <button type="button" className="btn plein" disabled={occupe} onClick={() => faire(async () => { const id = await abonner(l.cle!); setIci(id); if (!id) return 'Le navigateur n’a pas donné la permission.'; })}><Icone nom="bell" />Recevoir les alarmes critiques</button>
        : <p>{RAISON[e]}</p>}
      {dit && <p className={dit.faute ? 'petit defaut' : 'petit'} role="status">{dit.texte}</p>}
      {l.appareils.length > 0 && (
        <div className="liste">
          {l.appareils.map((a) => (
            <div key={a.id} className="rang paire">
              <span className="col" style={{ gap: 0 }}><span>{a.nom}{a.id === ici && ', cet appareil'}</span><span className="petit att">{a.recu_ts ? `Dernier envoi le ${dateLongue(a.recu_ts)}` : `Depuis le ${dateLongue(a.cree_ts)}`}</span></span>
              <button type="button" className="btn carre" disabled={occupe} aria-label={`Ne plus prévenir ${a.nom}`} title="Ne plus prévenir" onClick={() => faire(async () => { await retirer(a.id, a.id === ici); if (a.id === ici) setIci(null); })}><Icone nom="x" /></button>
            </div>
          ))}
        </div>
      )}
      <span className="petit att">Seulement les alarmes critiques ; Telegram continue comme avant. Le message passe, chiffré, par le service du navigateur (Google, Apple, Microsoft ou Mozilla).</span>
    </div>
  );
}
