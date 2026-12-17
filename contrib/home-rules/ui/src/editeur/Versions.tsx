import { ReloadOutlined } from '@ant-design/icons';
import { DiffEditor, type DiffOnMount } from '@monaco-editor/react';
import { App, Button, Modal, Popconfirm, Space, Table, Tag, Typography } from 'antd';
import React, { useCallback, useEffect, useRef, useState } from 'react';

import { api } from '../api';
import { canon, date } from '../outils';
import type { Contenu, Version } from '../types';

// Le DiffEditor de @monaco-editor/react libère ses modèles avant que le widget Monaco ne
// les détache (« TextModel got disposed before DiffEditorWidget model got reset »). Les
// modèles sont donc gardés au démontage et libérés juste après, une fois le widget détruit.
const Comparaison: React.FC<{ original: string; modifie: string }> = ({ original, modifie }) => {
  const modeles = useRef<{ dispose(): void; isDisposed(): boolean }[]>([]);
  useEffect(
    () => () => {
      const m = modeles.current;
      setTimeout(() => m.forEach((x) => x.isDisposed() || x.dispose()), 0);
    },
    [],
  );
  const monte: DiffOnMount = (editeur) => {
    const m = editeur.getModel();
    if (m) modeles.current = [m.original, m.modified];
  };
  return (
    <DiffEditor
      language="json"
      original={original}
      modified={modifie}
      keepCurrentOriginalModel
      keepCurrentModifiedModel
      onMount={monte}
      theme={document.documentElement.dataset.theme === 'sombre' ? 'vs-dark' : 'light'}
      options={{ readOnly: true, renderSideBySide: true, minimap: { enabled: false }, fontSize: 12, automaticLayout: true }}
    />
  );
};

const ORIGINES: Record<string, { nom: string; couleur: string }> = {
  fichier: { nom: 'fichier', couleur: 'default' },
  editeur: { nom: 'éditeur', couleur: 'blue' },
  etat: { nom: 'changement d’état', couleur: 'purple' },
  restauration: { nom: 'restauration', couleur: 'orange' },
};

/** JSON indenté aux clés triées : deux versions se comparent ligne à ligne. */
export const joli = (v: unknown) => JSON.stringify(JSON.parse(canon(v)), null, 2);

type Props = { id: string; actuel: Contenu; brouillon: Contenu; modifie: boolean; apresRestauration: () => void };

export const Versions: React.FC<Props> = ({ id, actuel, brouillon, modifie, apresRestauration }) => {
  const { message } = App.useApp();
  const [liste, setListe] = useState<Version[]>([]);
  const [charge, setCharge] = useState(false);
  const [diff, setDiff] = useState<{ v: number; texte: string; avec: 'enregistre' | 'brouillon' } | null>(null);

  const lire = useCallback(async () => {
    setCharge(true);
    try {
      setListe(await api.versions(id));
    } catch (e) {
      message.error(`Versions : ${(e as Error).message}`);
    } finally {
      setCharge(false);
    }
  }, [id, message]);

  useEffect(() => {
    lire();
  }, [lire, actuel]);

  const comparer = async (v: number, avec: 'enregistre' | 'brouillon') => {
    try {
      setDiff({ v, texte: joli(await api.version(id, v)), avec });
    } catch (e) {
      message.error((e as Error).message);
    }
  };

  const restaurer = async (v: number) => {
    try {
      const r = await api.restaurer(id, v);
      const ech = r.tests.filter((t) => !t.ok).length;
      message.success(`Version ${v} restaurée${r.version ? ` (nouvelle version ${r.version})` : ''}${ech ? `, ${ech} test(s) en échec` : ''}`);
      apresRestauration();
    } catch (e) {
      message.error(`Restauration impossible : ${(e as Error).message}`);
    }
  };

  return (
    <div className="hr-onglet">
      <Space wrap className="hr-barre">
        <Button icon={<ReloadOutlined />} onClick={lire} loading={charge}>
          Relire
        </Button>
        <Typography.Text type="secondary">
          Une version est enregistrée à chaque changement du fichier (200 gardées). Restaurer une version l’enregistre
          comme nouvelle version, après ses tests.
        </Typography.Text>
      </Space>
      <Table<Version>
        size="small"
        rowKey="id"
        loading={charge}
        dataSource={liste}
        pagination={{ pageSize: 25, hideOnSinglePage: true }}
        columns={[
          { title: 'Version', dataIndex: 'id', width: 90 },
          { title: 'Date', dataIndex: 'ts', width: 170, render: (t: number) => date(t) },
          {
            title: 'Origine',
            dataIndex: 'origine',
            width: 170,
            render: (o: string) => <Tag color={ORIGINES[o]?.couleur}>{ORIGINES[o]?.nom ?? o}</Tag>,
          },
          { title: 'Taille', dataIndex: 'taille', width: 110, render: (t: number) => `${(t / 1024).toFixed(1)} Ko` },
          {
            title: '',
            render: (_, v, i) => (
              <Space size={4}>
                <Button size="small" onClick={() => comparer(v.id, 'enregistre')}>
                  Comparer à l’enregistré
                </Button>
                {modifie && (
                  <Button size="small" onClick={() => comparer(v.id, 'brouillon')}>
                    Comparer au brouillon
                  </Button>
                )}
                {i > 0 && (
                  <Popconfirm
                    title={`Restaurer la version ${v.id} ?`}
                    description={modifie ? 'Les modifications non enregistrées seront perdues.' : 'Elle devient la version en service.'}
                    onConfirm={() => restaurer(v.id)}
                    okText="Restaurer"
                    cancelText="Annuler"
                  >
                    <Button size="small">Restaurer</Button>
                  </Popconfirm>
                )}
              </Space>
            ),
          },
        ]}
      />
      <Modal
        open={!!diff}
        onCancel={() => setDiff(null)}
        footer={null}
        width="90vw"
        title={diff ? `Version ${diff.v} (à gauche) ↔ ${diff.avec === 'enregistre' ? 'fichier enregistré' : 'brouillon de l’éditeur'} (à droite)` : ''}
        destroyOnClose
      >
        {diff && (
          <div style={{ height: '70vh' }}>
            <Comparaison original={diff.texte} modifie={joli(diff.avec === 'enregistre' ? actuel : brouillon)} />
          </div>
        )}
      </Modal>
    </div>
  );
};
