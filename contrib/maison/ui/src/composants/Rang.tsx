import { livre } from '../routes';
import { Icone } from './Icone';
import { Vers } from './Vers';

export function Rang({ icone, titre, texte, vers }: { icone: string; titre: string; texte: string; vers?: string }) {
  return (
    <Vers vers={vers} className="rang">
      <Icone nom={icone} />
      <span className="col" style={{ gap: 0 }}><span className="fort">{titre}</span><span className="petit att">{texte}</span></span>
      {vers && livre(vers) ? <Icone nom="chevron-right" /> : <span />}
    </Vers>
  );
}
