// Données partagées : catalogue d'objets et lieux (toute la page), rôles de l'automatisme
// ouvert (nœuds personnalisés du graphe).

import { App } from 'antd';
import React, { createContext, useCallback, useContext, useEffect, useMemo, useState } from 'react';

import { api } from './api';
import type { Lieux, Objet } from './types';

type Catalogue = {
  objets: Objet[];
  parId: Record<string, Objet>;
  lieux: Lieux;
  charge: boolean;
  recharger: () => Promise<void>;
  /** Écrit les lieux (et noms d'appareils) ; `texte` : message affiché en cas de succès. */
  enregistrerLieux: (l: Lieux, texte?: string) => Promise<boolean>;
};

const LIEUX_VIDES: Lieux = { etages: [], zones: [], affectations: {}, noms: {} };

const CtxCatalogue = createContext<Catalogue>({
  objets: [],
  parId: {},
  lieux: LIEUX_VIDES,
  charge: false,
  recharger: async () => {},
  enregistrerLieux: async () => false,
});

export const FournisseurCatalogue: React.FC<{ children: React.ReactNode }> = ({ children }) => {
  const { message } = App.useApp();
  const [objets, setObjets] = useState<Objet[]>([]);
  const [lieux, setLieux] = useState<Lieux>(LIEUX_VIDES);
  const [charge, setCharge] = useState(false);

  const recharger = useCallback(async () => {
    try {
      const [o, l] = await Promise.all([api.objets(), api.lieux()]);
      setObjets(o);
      setLieux({ etages: l.etages ?? [], zones: l.zones ?? [], affectations: l.affectations ?? {}, noms: l.noms ?? {} });
      setCharge(true);
    } catch (e) {
      message.error(`Catalogue : ${(e as Error).message}`);
    }
  }, [message]);

  const enregistrerLieux = useCallback(
    async (l: Lieux, texte?: string) => {
      try {
        const r = await api.ecrireLieux(l);
        setLieux({ etages: r.etages ?? [], zones: r.zones ?? [], affectations: r.affectations ?? {}, noms: r.noms ?? {} });
        // Les objets portent leur lieu (`etat.lieu`, `etat.etage`) : on relit.
        setObjets(await api.objets());
        message.success(texte ?? 'Lieux enregistrés');
        return true;
      } catch (e) {
        message.error(`Lieux non enregistrés : ${(e as Error).message}`);
        return false;
      }
    },
    [message],
  );

  useEffect(() => {
    recharger();
    const t = setInterval(() => {
      api.objets().then(setObjets).catch(() => {});
    }, 30_000);
    return () => clearInterval(t);
  }, [recharger]);

  const valeur = useMemo<Catalogue>(
    () => ({
      objets,
      parId: Object.fromEntries(objets.map((o) => [o.id, o])),
      lieux,
      charge,
      recharger,
      enregistrerLieux,
    }),
    [objets, lieux, charge, recharger, enregistrerLieux],
  );

  return <CtxCatalogue.Provider value={valeur}>{children}</CtxCatalogue.Provider>;
};

export const useCatalogue = () => useContext(CtxCatalogue);

/** Rôles de l'automatisme ouvert (rôle → objet), lus par les nœuds personnalisés. */
export const CtxRoles = createContext<Record<string, string>>({});
export const useRoles = () => useContext(CtxRoles);

/** Nom lisible d'un lieu (zone ou étage). */
export function nomLieu(l: Lieux, id?: string | null): string {
  if (!id) return '';
  return l.zones.find((z) => z.id === id)?.nom ?? l.etages.find((e) => e.id === id)?.nom ?? id;
}
