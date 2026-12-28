import { basculerTheme, useSombre } from '../theme';
import { Icone } from './Icone';

/** Clair ou sombre, d'un appui, sur toutes les pages : dans le menu, ou dans l'en-tête sur téléphone. */
export function BoutonTheme({ classe }: { classe: string }) {
  const sombre = useSombre();
  return (
    <button className={classe} onClick={basculerTheme} aria-label={sombre ? 'Passer en thème clair' : 'Passer en thème sombre'} title={sombre ? 'Passer en clair' : 'Passer en sombre'}>
      <Icone nom={sombre ? 'sun' : 'moon'} /><span>{sombre ? 'Clair' : 'Sombre'}</span>
    </button>
  );
}
