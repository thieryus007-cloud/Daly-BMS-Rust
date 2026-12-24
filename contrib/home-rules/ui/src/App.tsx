import { JdmConfigProvider } from '@gorules/jdm-editor';
import { App as AntApp, Badge, Layout, Menu, Space, Switch, Tag, Tooltip, Typography } from 'antd';
import React, { useCallback, useEffect, useState } from 'react';

import { api } from './api';
import { FournisseurCatalogue } from './contexte';
import { Automatismes } from './pages/Automatismes';
import { Changements } from './pages/Changements';
import { Editeur } from './pages/Editeur';
import { Energie } from './pages/Energie';
import { type OngletAppareils, PageAppareils } from './pages/Appareils';
import { Journal } from './pages/Journal';
import type { Sante } from './types';

export type OngletAut = 'graphes' | 'programmes';
export type Route =
  | { page: 'automatismes'; onglet?: OngletAut }
  | { page: 'editeur'; id: string }
  | { page: 'appareils'; onglet: OngletAppareils; appareil?: string }
  | { page: 'journal'; automatisme?: string }
  | { page: 'energie' }
  | { page: 'changements' };

function lireRoute(): Route {
  const h = decodeURIComponent(location.hash.replace(/^#\/?/, ''));
  const [chemin, q] = h.split('?');
  const p = chemin.split('/').filter(Boolean);
  const params = new URLSearchParams(q ?? '');
  switch (p[0]) {
    case 'automatisme':
      return p[1] ? { page: 'editeur', id: p[1] } : { page: 'automatismes' };
    case 'automatismes': {
      const o = params.get('onglet');
      return { page: 'automatismes', onglet: o === 'programmes' || o === 'graphes' ? o : undefined };
    }
    // Lieux et objets sont devenus l'onglet « Lieux » et la liste des appareils.
    case 'lieux':
      return { page: 'appareils', onglet: 'lieux' };
    case 'objets':
    case 'appareils':
      return {
        page: 'appareils',
        onglet: p[1] === 'lieux' || p[1] === 'registre' ? p[1] : 'appareils',
        appareil: params.get('appareil') ?? undefined,
      };
    case 'journal':
      return { page: 'journal', automatisme: params.get('automatisme') ?? undefined };
    case 'energie':
      return { page: 'energie' };
    case 'changements':
      return { page: 'changements' };
    default:
      return { page: 'automatismes' };
  }
}

/** Modifications non enregistrées dans l'éditeur : demander avant de quitter la page. */
export const garde = { modifie: false };
const QUITTER = 'Des modifications ne sont pas enregistrées. Quitter quand même ?';

export function aller(hash: string) {
  if (location.hash === hash) return;
  if (garde.modifie && !window.confirm(QUITTER)) return;
  garde.modifie = false;
  location.hash = hash;
}

const Coquille: React.FC<{ sombre: boolean; setSombre: (v: boolean) => void }> = ({ sombre, setSombre }) => {
  const [route, setRoute] = useState<Route>(lireRoute);
  const [sante, setSante] = useState<Sante | null>(null);
  const [hors, setHors] = useState(false);

  useEffect(() => {
    let precedent = location.hash;
    const f = () => {
      if (garde.modifie && !window.confirm(QUITTER)) {
        history.pushState(null, '', precedent);
        return;
      }
      garde.modifie = false;
      precedent = location.hash;
      setRoute(lireRoute());
    };
    window.addEventListener('hashchange', f);
    const avant = (e: BeforeUnloadEvent) => {
      if (garde.modifie) e.preventDefault();
    };
    window.addEventListener('beforeunload', avant);
    return () => {
      window.removeEventListener('hashchange', f);
      window.removeEventListener('beforeunload', avant);
    };
  }, []);

  const lireSante = useCallback(() => {
    api
      .sante()
      .then((s) => {
        setSante(s);
        setHors(false);
      })
      .catch(() => setHors(true));
  }, []);

  useEffect(() => {
    lireSante();
    const t = setInterval(lireSante, 10_000);
    return () => clearInterval(t);
  }, [lireSante]);

  const cle = route.page === 'editeur' ? 'automatismes' : route.page;
  const tableau = `${location.protocol}//${location.hostname}:8080/dashboard`;

  return (
    <Layout className="hr-page">
      <Layout.Header className="hr-entete">
        <a className="hr-marque" onClick={() => aller('#/automatismes')}>
          <span className="hr-marque__icone">🏠</span>
          <span>Automatismes</span>
        </a>
        <Menu
          mode="horizontal"
          selectedKeys={[cle]}
          className="hr-menu"
          onClick={(e) => aller(`#/${e.key}`)}
          items={[
            { key: 'automatismes', label: 'Automatismes' },
            { key: 'appareils', label: 'Appareils' },
            { key: 'journal', label: 'Journal' },
            { key: 'energie', label: 'Énergie' },
            { key: 'changements', label: 'Changements' },
          ]}
        />
        <Space size="small" className="hr-entete__droite">
          {hors ? (
            <Tag color="red">service injoignable</Tag>
          ) : sante ? (
            <Tooltip
              title={
                <div>
                  <div>
                    home-rules {sante.version}, {sante.moteur}
                  </div>
                  <div>
                    Automatismes : {sante.automatismes.actif} actif(s), {sante.automatismes.observation} en observation,{' '}
                    {sante.automatismes.inactif} inactif(s)
                  </div>
                  <div>
                    Évaluations {sante.compteurs.evaluations} · envoyées {sante.compteurs.envoyees} · observées{' '}
                    {sante.compteurs.observees} · refusées {sante.compteurs.refusees} · ignorées {sante.compteurs.ignorees} ·
                    erreurs {sante.compteurs.erreurs}
                  </div>
                  <div>
                    Minuteries en attente : {sante.minuteries} · Telegram : {sante.telegram ? 'configuré' : 'non configuré'}
                  </div>
                </div>
              }
            >
              <Space size={4}>
                <Badge status={sante.mqtt ? 'success' : 'error'} text={sante.mqtt ? 'MQTT' : 'MQTT coupé'} />
                <Tag color={sante.arme ? 'green' : 'orange'}>{sante.arme ? 'armé' : 'démarrage'}</Tag>
                <Typography.Text type="secondary" className="hr-petit">
                  {sante.objets} objets · {sante.compteurs.evaluations} éval.
                </Typography.Text>
              </Space>
            </Tooltip>
          ) : null}
          <Tooltip title="Thème sombre">
            <Switch size="small" checked={sombre} onChange={setSombre} checkedChildren="☾" unCheckedChildren="☀" />
          </Tooltip>
          <a href={tableau} className="hr-petit">
            Tableau de bord ↗
          </a>
        </Space>
      </Layout.Header>
      <Layout.Content className={route.page === 'editeur' ? 'hr-contenu hr-contenu--plein' : 'hr-contenu'}>
        {route.page === 'automatismes' && <Automatismes onglet={route.onglet} />}
        {route.page === 'editeur' && <Editeur key={route.id} id={route.id} />}
        {route.page === 'appareils' && <PageAppareils onglet={route.onglet} appareil={route.appareil} />}
        {route.page === 'journal' && <Journal automatisme={route.automatisme} />}
        {route.page === 'energie' && <Energie />}
        {route.page === 'changements' && <Changements />}
      </Layout.Content>
    </Layout>
  );
};

export const Racine: React.FC = () => {
  const [sombre, setSombreEtat] = useState(() => localStorage.getItem('home-rules.theme') === 'sombre');
  const setSombre = (v: boolean) => {
    setSombreEtat(v);
    localStorage.setItem('home-rules.theme', v ? 'sombre' : 'clair');
  };
  useEffect(() => {
    document.documentElement.dataset.theme = sombre ? 'sombre' : 'clair';
  }, [sombre]);
  return (
    <JdmConfigProvider theme={{ mode: sombre ? 'dark' : 'light', token: { borderRadius: 6 } }}>
      <AntApp>
        <FournisseurCatalogue>
          <Coquille sombre={sombre} setSombre={setSombre} />
        </FournisseurCatalogue>
      </AntApp>
    </JdmConfigProvider>
  );
};
