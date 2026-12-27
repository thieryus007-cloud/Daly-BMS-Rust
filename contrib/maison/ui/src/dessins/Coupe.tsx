import type { CSSProperties } from 'react';
import { Icone } from '../composants/Icone';
import { useMaintenant } from '../crochets';
import { ABSENT, hhmm, minuit, nombre } from '../format';
import type { Piece, Registre, Zone } from '../types';

export type VueCoupe = 'tout' | 'temperature' | 'lumieres';

/** L'étage est déjà écrit à gauche : « Salle de bain » suffit, et se dit « Bain ». */
const nomCase = (z: Zone) => (z.nom === 'Salle de bain' ? 'Bain' : z.nom);
const degres = (c: number | null) => (c === null ? ABSENT : `${nombre(c, 1)}°`);

/** Du frais (14 °C) au chaud (24 °C), neutre à 19 °C. */
export function teinte(c: number | null): string | undefined {
  if (c === null) return undefined;
  const k = Math.max(-1, Math.min(1, (c - 19) / 5));
  return `color-mix(in srgb, var(${k < 0 ? '--m-frais' : '--m-chaud'}) ${Math.round(Math.abs(k) * 22)}%, var(--s-surface-2))`;
}

function Case({ z, p, vue, maintenant }: { z: Zone; p: Piece; vue: VueCoupe; maintenant: number }) {
  const eclairee = vue !== 'temperature' && (p.lumiere === 'chaude' || p.lumiere === 'froide'), effet = p.clim === 'chauffe' ? 'flame' : p.clim === 'refroidit' ? 'snowflake' : null;
  const bas = () => {
    if (vue === 'temperature') return p.vide ? null : <span className={p.q === 'perimee' ? 'att' : undefined}>{degres(p.temperature_c)}</span>;
    if (vue === 'lumieres') return p.lumiere && <><Icone nom="lightbulb" />{p.lumiere === 'eteinte' ? <span className="att">Éteinte</span> : 'Allumée'}</>;
    if (p.temperature_c !== null) return <><span className={p.q === 'perimee' ? 'att' : undefined}>{degres(p.temperature_c)}</span>{effet && <Icone nom={effet} />}</>;
    if (p.icone) return <><Icone nom={p.icone} />{p.texte}</>;
    if (p.lumiere) return <Icone nom="lightbulb" />;
    return p.dernier_passage && p.dernier_passage >= minuit(maintenant) ? <span className="att tab">{hhmm(p.dernier_passage)}</span> : null;
  };
  return (
    <div className={`piece${p.vide ? ' vide' : ''}${eclairee ? ` eclairee${p.lumiere === 'froide' ? ' froide' : ''}` : ''}`} style={{ background: vue === 'temperature' ? teinte(p.temperature_c) : undefined } as CSSProperties}>
      <span className="nom coupe-txt" title={z.nom}>{nomCase(z)}</span>
      {vue === 'tout' && p.presence && <i className="presence" title="Quelqu’un"><span className="hors-vue">Quelqu’un</span></i>}
      <span className="bas-piece">{bas()}</span>
    </div>
  );
}

/** La maison en coupe : une ligne par étage, extérieurs à droite. */
export function Coupe({ registre: r, pieces, vue }: { registre: Registre; pieces: Record<string, Piece>; vue: VueCoupe }) {
  const maintenant = useMaintenant(60000), etages = [...r.etages].sort((a, b) => b.niveau - a.niveau);
  const une = (z: Zone) => pieces[z.id] && <Case key={z.id} z={z} p={pieces[z.id]} vue={vue} maintenant={maintenant} />;
  return (
    <div className="coupe">
      {etages.map((e) => {
        const zones = r.zones.filter((z) => z.etage === e.id), dedans = zones.filter((z) => !z.exterieur), dehors = zones.filter((z) => z.exterieur && !pieces[z.id]?.vide);
        return (
          <div key={e.id} className="etage">
            <span className="niveau">{e.nom}</span>
            <div className="pieces">{dedans.map(une)}</div>
            <div className="dehors-c">{dehors.map(une)}</div>
          </div>
        );
      })}
      <div className="sol" />
    </div>
  );
}
