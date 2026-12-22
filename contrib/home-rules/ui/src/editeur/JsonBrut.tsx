import { DownloadOutlined, UploadOutlined } from '@ant-design/icons';
import { Editor } from '@monaco-editor/react';
import { Alert, App, Button, Space, Typography, Upload } from 'antd';
import React, { useEffect, useState } from 'react';

import { canon } from '../outils';
import type { Contenu } from '../types';

type Props = { id: string; doc: Contenu; appliquer: (c: Contenu) => void };

/** Le fichier de l'automatisme tel quel : on peut l'écrire à la main ici, ou importer un
 *  fichier écrit ailleurs. L'identifiant ne change pas (il nomme le fichier). */
export const JsonBrut: React.FC<Props> = ({ id, doc, appliquer }) => {
  const { message } = App.useApp();
  const [texte, setTexte] = useState(() => JSON.stringify(doc, null, 2));
  const [erreur, setErreur] = useState<string | null>(null);

  let ecart = true;
  try {
    ecart = canon(JSON.parse(texte)) !== canon(doc);
  } catch {
    ecart = true;
  }

  useEffect(() => {
    // Le brouillon a changé ailleurs (graphe, réglages) et le texte n'a pas d'édition propre.
    setTexte((t) => {
      try {
        if (canon(JSON.parse(t)) === canon(doc)) return t;
      } catch {
        return t;
      }
      return JSON.stringify(doc, null, 2);
    });
    // eslint-disable-next-line react-hooks/exhaustive-deps
  }, [canon(doc)]);

  const verifier = (t: string): Contenu | null => {
    try {
      const c = JSON.parse(t);
      if (!c || typeof c !== 'object' || Array.isArray(c)) throw new Error('le fichier doit être un objet JSON');
      if (!c.santuario || typeof c.santuario !== 'object') throw new Error('clé « santuario » absente');
      if (c.programme !== undefined) {
        if (c.nodes !== undefined || c.edges !== undefined) throw new Error('graphe (« nodes », « edges ») ou programme, pas les deux');
        if (!c.programme || typeof c.programme.blocks !== 'object' || typeof c.programme.links !== 'object')
          throw new Error('programme sans « blocks » ou « links »');
      } else if (!Array.isArray(c.nodes) || !Array.isArray(c.edges)) throw new Error('graphe sans « nodes » ou « edges »');
      if (c.santuario.id !== id) throw new Error(`santuario.id vaut « ${c.santuario.id} » : il doit rester « ${id} »`);
      setErreur(null);
      return c as Contenu;
    } catch (e) {
      setErreur((e as Error).message);
      return null;
    }
  };

  const telecharger = () => {
    const b = new Blob([JSON.stringify(doc, null, 2) + '\n'], { type: 'application/json' });
    const a = document.createElement('a');
    a.href = URL.createObjectURL(b);
    a.download = `${id}.json`;
    a.click();
    URL.revokeObjectURL(a.href);
  };

  return (
    <div className="hr-onglet hr-onglet--plein">
      <Space wrap className="hr-barre">
        <Button
          type="primary"
          disabled={!ecart}
          onClick={() => {
            const c = verifier(texte);
            if (c) {
              appliquer(c);
              message.success('Appliqué au brouillon : « Enregistrer » pour l’écrire');
            }
          }}
        >
          Appliquer au brouillon
        </Button>
        <Button disabled={!ecart} onClick={() => (setTexte(JSON.stringify(doc, null, 2)), setErreur(null))}>
          Revenir au brouillon
        </Button>
        <Button icon={<DownloadOutlined />} onClick={telecharger}>
          Télécharger {id}.json
        </Button>
        <Upload
          accept=".json,application/json"
          showUploadList={false}
          beforeUpload={async (f) => {
            const t = await f.text();
            try {
              const c = JSON.parse(t);
              if (c?.santuario && c.santuario.id !== id) c.santuario.id = id;
              setTexte(JSON.stringify(c, null, 2));
              message.info('Fichier chargé dans l’éditeur ci-dessous : « Appliquer au brouillon » pour le prendre');
            } catch (e) {
              message.error(`Fichier illisible : ${(e as Error).message}`);
            }
            return false;
          }}
        >
          <Button icon={<UploadOutlined />}>Importer un fichier…</Button>
        </Upload>
        <Typography.Text type="secondary" className="hr-petit">
          Même fichier que <code>/var/lib/home-rules/automatismes/{id}.json</code> : graphe JDM de GoRules et clé{' '}
          <code>santuario</code>.
        </Typography.Text>
      </Space>
      {erreur && <Alert type="error" showIcon message={erreur} className="hr-barre" />}
      <div className="hr-editeur-json hr-editeur-json--plein">
        <Editor
          language="json"
          value={texte}
          onChange={(t) => setTexte(t ?? '')}
          theme={document.documentElement.dataset.theme === 'sombre' ? 'vs-dark' : 'light'}
          options={{ minimap: { enabled: false }, fontSize: 12, tabSize: 2, automaticLayout: true, scrollBeyondLastLine: false }}
        />
      </div>
    </div>
  );
};
