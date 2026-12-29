import * as Dialogue from '@radix-ui/react-dialog';
import { useState } from 'react';
import { Carte } from '../../composants/Carte';
import { Icone } from '../../composants/Icone';
import { Interrupteur } from '../../composants/Interrupteur';
import { Vide } from '../../composants/Vide';
import { annoncer, useSujet } from '../../crochets';
import { usePreference } from '../../preferences';
import type { Camera } from '../../types';
import { CHOIX, type Choix } from './Orientation';
import { Vignette } from './Vignette';

/** Toutes les caméras, dans Sécurité ; rien tant qu'aucune n'est configurée. */
export function Cameras({ ordre }: { ordre?: number }) {
  const l = useSujet('cameras'), { changer } = usePreference<Choix>('cameras', CHOIX), [mur, setMur] = useState(false);
  if (!l?.length) return null;
  const coupees = l[0].coupee; // du flux, pour que tous les écrans le sachent aussitôt
  const couper = (v: boolean) => void changer((p) => ({ ...p, coupees: v })).then((e) => annoncer(e ?? (v ? 'Caméras coupées.' : 'Caméras rétablies.')));
  return (
    <Carte titre="Caméras" ordre={ordre} plus={!coupees && l.length > 1 && <button type="button" className="lien pousse" onClick={() => setMur(true)}><Icone nom="monitor" />Mur d’images</button>}>
      {coupees ? <Vide icone="cctv" texte="Les caméras sont coupées : aucune image n’est prise." /> : <div className={`cameras n-${Math.min(4, l.length)}`}>{l.map((c) => <Vignette key={c.id} c={c} />)}</div>}
      <div className="ligne pied-c">
        <span className="petit att">Aucun enregistrement. Les images restent dans la maison.</span>
        <span className="ligne pousse"><span>Couper les caméras</span><Interrupteur marche={coupees} libelle="Couper les caméras" surChoix={couper} /></span>
      </div>
      {mur && <Mur l={l} fermer={() => setMur(false)} />}
    </Carte>
  );
}

/** Les images seules, sur tout l'écran ; le plein écran du navigateur s'y ajoute quand il existe. */
function Mur({ l, fermer }: { l: Camera[]; fermer: () => void }) {
  const quitter = () => { if (document.fullscreenElement) void document.exitFullscreen().catch(() => { /* déjà quitté */ }); fermer(); };
  return (
    <Dialogue.Root open onOpenChange={(o) => { if (!o) quitter(); }}>
      <Dialogue.Portal>
        <Dialogue.Content className={`mur-c n-${Math.min(4, l.length)}`} data-theme="sombre" aria-describedby={undefined} onOpenAutoFocus={() => { if (document.fullscreenEnabled) void document.documentElement.requestFullscreen().catch(() => { /* refusé */ }); }}>
          <Dialogue.Title className="hors-vue">Mur d’images</Dialogue.Title>
          {l.map((c) => <Vignette key={c.id} c={c} nue />)}
          <Dialogue.Close className="fermer" aria-label="Fermer"><Icone nom="x" /></Dialogue.Close>
        </Dialogue.Content>
      </Dialogue.Portal>
    </Dialogue.Root>
  );
}

/** La ou les caméras d'une pièce ou d'un extérieur. */
export function CamerasDe({ lieu, ordre }: { lieu: string; ordre?: number }) {
  const l = useSujet('cameras')?.filter((c) => c.lieu === lieu);
  if (!l?.length) return null;
  return <Carte titre={l.length > 1 ? 'Caméras' : 'Caméra'} ordre={ordre}>{l[0].coupee ? <Vide icone="cctv" texte="Les caméras sont coupées." /> : <div className={`cameras n-${Math.min(2, l.length)}`}>{l.map((c) => <Vignette key={c.id} c={c} />)}</div>}</Carte>;
}
