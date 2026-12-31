import type { JdmConfigProviderProps } from '@gorules/jdm-editor';
import { useSyncExternalStore } from 'react';

/** Thème commun aux pages de la maison : choisi et gardé par /socle/theme.js, dessiné avec les
 *  jetons de /socle/design-tokens.css. */

declare global {
  interface Window {
    socleTheme?: { sombre(): boolean; basculer(): void };
  }
}

const abonner = (f: () => void) => {
  window.addEventListener('socle-theme', f);
  return () => window.removeEventListener('socle-theme', f);
};

export const useSombre = (): boolean => useSyncExternalStore(abonner, () => !!window.socleTheme?.sombre());

/** Valeur actuelle d'un jeton (couleur, police). */
export const jeton = (nom: string): string => getComputedStyle(document.documentElement).getPropertyValue(nom).trim();

/** Jetons du socle traduits pour antd et l'éditeur GoRules, qui calculent leurs nuances. */
export function themeAntd(sombre: boolean): JdmConfigProviderProps['theme'] {
  const surface = jeton('--s-surface');
  const bordure = jeton('--s-bordure');
  const action = { colorPrimary: jeton('--s-marche-fond'), primaryColor: jeton('--s-marche-encre') };
  return {
    mode: sombre ? 'dark' : 'light',
    token: {
      fontFamily: jeton('--s-police'),
      borderRadius: 10,
      colorPrimary: jeton('--s-accent'),
      colorLink: jeton('--s-lien'),
      colorTextBase: jeton('--s-texte'),
      colorText: jeton('--s-texte'),
      colorTextSecondary: jeton('--s-texte-attenue'),
      colorTextDescription: jeton('--s-texte-attenue'),
      colorBgLayout: jeton('--s-fond'),
      colorBgContainer: surface,
      colorBgElevated: surface,
      colorBorder: bordure,
      colorBorderSecondary: bordure,
      colorError: jeton('--s-alarme-critique'),
    },
    components: {
      Button: { ...action, colorPrimaryHover: jeton('--s-proc-marche'), colorPrimaryActive: jeton('--s-proc-marche'), primaryShadow: 'none' },
      Table: { headerBg: jeton('--s-surface-2'), headerColor: jeton('--s-texte-attenue'), rowHoverBg: jeton('--s-surface-2') },
      Segmented: { trackBg: jeton('--s-surface-2'), itemSelectedBg: surface },
    },
  };
}
