import { useState } from 'react';
import { Glisse } from '../../composants/Glisse';
import { Interrupteur } from '../../composants/Interrupteur';
import { Couleur, Teinte } from '../../composants/Teinte';
import { Pourquoi } from '../../composants/Pourquoi';
import { useActives, useCommande, usePoints } from '../../crochets';
import { pourcent } from '../../format';
import { commandable, couleurLampe, LUS, permis } from '../../presenter';
import type { Objet } from '../../types';
import { Automatismes, Echec, enTout, Passe } from './Communs';

/** Commandes et passé d'une lampe (ecrans/05-lumieres.md § 4). */
export function Lampe({ o, joignable }: { o: Objet; joignable: boolean }) {
  const lire = usePoints(o.id, LUS.lampe), actives = useActives(), nb = (c: string) => { const v = lire(c)?.v; return typeof v === 'number' ? v : null; };
  const [marche, basculer] = useCommande(o.id, 'on'), [niveau, regler] = useCommande(o.id, 'brightness_pct'), [blanc, teinter] = useCommande(o.id, 'color_temp_k'), [couleur, colorer] = useCommande(o.id, 'couleur'), [glisse, setGlisse] = useState<number | null>(null);
  const a = permis(o, lire, { actives, marche, niveau }), fige = !a || a.desactive, allumee = a ? a.marche : lire('on')?.v === true, clarte = a ? a.niveau : allumee ? nb('brightness_pct') : 0;
  const def = o.points.find((p) => p.cle === 'color_temp_k'), enCouleur = lire('color_mode')?.v === 'hs' && (nb('saturation_pct') ?? 0) >= 20;
  const voulue = couleur.etape === 'demande' ? (couleur.voulu as { hue: number; saturation: number }) : null, teinte = blanc.etape === 'demande' ? null : (voulue?.hue ?? (enCouleur ? nb('hue_deg') : null));
  const k = blanc.etape === 'demande' ? Number(blanc.voulu) : teinte === null ? nb('color_temp_k') : null, montre = glisse ?? clarte;
  return (
    <>
      <div className="col" style={{ gap: 18 }}>
        <div className="ligne"><span className="fort">Marche</span><span className="pousse"><Interrupteur marche={allumee} libelle={o.court} desactive={fige} surChoix={basculer} /></span></div>
        {o.points.some((p) => p.cle === 'brightness_pct') && (
          <div className="col" style={{ gap: 8 }}>
            <div className="ligne petit"><span className="fort">Luminosité</span><span className="pousse tab">{montre ? pourcent(montre) : 'Éteinte'}</span></div>
            <Glisse haut valeur={clarte} libelle={`${o.court}, luminosité`} dire={(v) => `${Math.round(v)} pour cent`} desactive={fige} couleur={montre ? `rgb(${couleurLampe(lire) ?? 'var(--m-lueur)'})` : undefined} surChoix={regler} surGlisse={setGlisse} />
          </div>
        )}
        {def && commandable(o, 'color_temp_k') && <Teinte valeur={k} min={def.min ?? 2200} max={def.max ?? 6500} nom={o.court} desactive={fige} surChoix={teinter} />}
        {o.points.some((p) => p.cle === 'hue_deg') && <Couleur teinte={teinte} saturation={voulue?.saturation ?? nb('saturation_pct')} nom={o.court} desactive={fige} surChoix={colorer} surBlanc={() => teinter(4000)} />}
        <Echec objet={o.id} cles={['on', 'brightness_pct', 'color_temp_k', 'couleur']} />
        <Empeche joignable={joignable} actives={actives} eteinte={!allumee && !fige} />
      </div>
      <Pourquoi o={o} relire={lire('on')?.ts ?? 0} />
      <Passe point={`${o.id}/on`} dire={enTout('Allumée')} lueur="var(--m-lueur)" />
      <Automatismes objet={o.id} pause="En pause, le capteur n’allume plus cette lampe." />
    </>
  );
}
/** Pourquoi une commande est grisée, ou ce qu'elle attend. */
export function Empeche({ joignable, actives, eteinte }: { joignable: boolean; actives: string; eteinte?: boolean }) {
  const t = !joignable ? 'Cet appareil ne répond pas : rien ne peut lui être demandé.' : actives === 'non' ? 'Les commandes ne sont pas encore en service sur ces écrans.' : actives === 'coupe' ? 'Liaison coupée : les commandes reviendront avec elle.' : eteinte ? 'La teinte choisie s’appliquera à l’allumage.' : null;
  return t && <p className="petit att" style={{ margin: 0 }}>{t}</p>;
}
