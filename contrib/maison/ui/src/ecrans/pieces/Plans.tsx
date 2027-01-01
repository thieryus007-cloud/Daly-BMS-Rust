import { useState } from 'react';
import { Carte } from '../../composants/Carte';
import { Icone } from '../../composants/Icone';
import { Segments } from '../../composants/Segments';
import { Vide } from '../../composants/Vide';
import { remplacer } from '../../routes';
import { adresse, fichier, type Niveau, type Sommaire } from './etages';
import '../../styles/maquette.css';

/** Le plan coté d'un niveau. Il se lit en grand : sur un téléphone, il défile dans son cadre. */
export default function Plans({ s, niveau }: { s: Sommaire; niveau: Niveau | null }) {
  const avec = s.niveaux.filter((n) => n.plan), n = avec.find((x) => x.id === niveau?.id) ?? avec[0], [manque, setManque] = useState<string | null>(null);
  if (!n) return <Carte titre="Plans"><Vide icone="layers" texte="Aucun plan pour le moment." /></Carte>;
  return (
    <Carte titre={n.nom} plus={<Segments classe="pousse niveaux-m" libelle="Niveau" valeurs={avec.map((x) => [x.id, x.nom] as const)} actif={n.id} surChoix={(x) => remplacer(adresse('plans', x))} />}>
      {manque === n.id ? <Vide icone="cloud-off" texte="Ce plan ne se charge pas." />
        : <div className="plan-m" tabIndex={0} role="group" aria-label={`Plan coté, ${n.nom}`}><img key={n.id} src={fichier(n.plan!)} alt={`Plan coté, ${n.nom}`} onError={() => setManque(n.id)} /></div>}
      {(n.note || s.pdf) && <div className="ligne pied-m">{n.note && <span className="petit att">{n.note}</span>}{s.pdf && <a className="btn pousse" href={fichier(s.pdf)} target="_blank" rel="noreferrer"><Icone nom="external-link" />Tous les plans (PDF)</a>}</div>}
    </Carte>
  );
}
