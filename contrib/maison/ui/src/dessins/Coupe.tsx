import type { CSSProperties } from 'react';
import { Icone } from '../composants/Icone';
import { Vers } from '../composants/Vers';
import { commandes, useActives, useMaintenant } from '../crochets';
import { ABSENT, hhmm, minuit, nombre, pourcent } from '../format';
import { livre } from '../routes';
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

interface DeCase { z: Zone; p: Piece; vue: VueCoupe; maintenant: number; appareils?: number; lampes?: string[] }
function Case({ z, p, vue, maintenant, appareils, lampes = [] }: DeCase) {
  const actives = useActives(), vers = `/pieces/${z.id}`, allumee = p.lumiere === 'chaude' || p.lumiere === 'froide';
  // Appuyer sur l'ampoule commande les lampes de la pièce ; ailleurs, la pièce s'ouvre.
  const ampoule = vue === 'lumieres' && p.lumiere && lampes.length > 0 && actives !== 'non' && <button type="button" className="ampoule" disabled={actives === 'coupe'} aria-pressed={allumee} aria-label={`${allumee ? 'Éteindre' : 'Allumer'}, ${z.court}`} onClick={() => lampes.forEach((id) => void commandes.envoyer(id, 'on', !allumee))}><Icone nom="lightbulb" /></button>;
  const plus = appareils === undefined || vue !== 'tout' ? null : p.humidite_pct !== null ? <span className="ligne" style={{ gap: 4 }} title="Humidité"><Icone nom="droplet" /><span className="hors-vue">Humidité </span>{pourcent(p.humidite_pct)}</span> : `${appareils} appareil${appareils > 1 ? 's' : ''}`;
  const eclairee = vue !== 'temperature' && (p.lumiere === 'chaude' || p.lumiere === 'froide'), effet = p.clim === 'chauffe' ? 'flame' : p.clim === 'refroidit' ? 'snowflake' : null;
  const bas = () => {
    if (vue === 'temperature') return p.vide ? null : <span className={p.q === 'perimee' ? 'att' : undefined}>{degres(p.temperature_c)}</span>;
    if (vue === 'lumieres') return p.lumiere && <>{ampoule || <Icone nom="lightbulb" />}{p.lumiere === 'eteinte' ? <span className="att">Éteinte</span> : 'Allumée'}</>;
    if (p.temperature_c !== null) return <><span className={p.q === 'perimee' ? 'att' : undefined}>{degres(p.temperature_c)}</span>{effet && <Icone nom={effet} />}</>;
    if (p.icone) return <><Icone nom={p.icone} />{p.texte}</>;
    if (p.lumiere) return <Icone nom="lightbulb" />;
    return p.dernier_passage && p.dernier_passage >= minuit(maintenant) ? <span className="att tab">{hhmm(p.dernier_passage)}</span> : null;
  };
  return (
    <div className={`piece${p.vide ? ' vide' : ''}${eclairee ? ` eclairee${p.lumiere === 'froide' ? ' froide' : ''}` : ''}`} style={{ background: vue === 'temperature' ? teinte(p.temperature_c) : undefined } as CSSProperties}>
      {livre(vers) ? <Vers vers={vers} className="nom coupe-txt etire" title={z.nom}>{nomCase(z)}</Vers> : <span className="nom coupe-txt" title={z.nom}>{nomCase(z)}</span>}
      {vue === 'tout' && p.presence && <i className="presence" title="Quelqu’un"><span className="hors-vue">Quelqu’un</span></i>}
      <span className="bas-piece">{bas()}</span>
      {plus && !p.vide && <span className="plus-piece petit att">{plus}</span>}
    </div>
  );
}

/** La maison en coupe : une ligne par étage, extérieurs à droite. */
export function Coupe({ registre: r, pieces, vue, grande }: { registre: Registre; pieces: Record<string, Piece>; vue: VueCoupe; grande?: boolean }) {
  const maintenant = useMaintenant(60000), etages = [...r.etages].sort((a, b) => b.niveau - a.niveau);
  const ici = (z: Zone) => r.objets.filter((o) => o.lieu === z.id && !o.masque);
  const une = (z: Zone) => pieces[z.id] && <Case key={z.id} z={z} p={pieces[z.id]} vue={vue} maintenant={maintenant} appareils={grande ? ici(z).length : undefined} lampes={ici(z).filter((o) => o.genre === 'lampe' && o.points.some((p) => p.cle === 'on')).map((o) => o.id)} />;
  return (
    <div className={grande ? 'coupe grande' : 'coupe'}>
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
