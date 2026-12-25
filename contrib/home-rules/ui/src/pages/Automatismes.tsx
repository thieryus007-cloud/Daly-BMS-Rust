import { CopyOutlined, DeleteOutlined, PlusOutlined, ReloadOutlined, SettingOutlined, SyncOutlined } from '@ant-design/icons';
import {
  Alert,
  App,
  Button,
  Form,
  Input,
  Modal,
  Popconfirm,
  Radio,
  Segmented,
  Select,
  Space,
  Spin,
  Table,
  Tabs,
  Tag,
  Tooltip,
  Typography,
} from 'antd';
import React, { useCallback, useEffect, useMemo, useRef, useState } from 'react';

import { aller, type OngletAut } from '../App';
import { api, ErreurApi } from '../api';
import { libelleObjet, SelecteurObjet } from '../composants/SelecteurObjet';
import { useCatalogue } from '../contexte';
import { MODELES, MODELES_PROGRAMMES } from '../modeles';
import { date, depuis, genre, GENRES, ID_VALIDE, idLibre, renouvelerUuids, resumeDeclencheur, slug } from '../outils';
import type { Brouillon, Contenu, EtatAut, FicheAut, ListeAut, Objet, ResultatRejeu, ResultatTest } from '../types';

/** Filtres de la liste et onglet ouvert, gardés pendant la session (retour depuis l'éditeur). */
type Filtres = { recherche: string; etats: EtatAut[]; genres: string[]; lieu?: string; onglet?: OngletAut };
const CLE_FILTRES = 'home-rules.filtres-automatismes';
const SANS_FILTRE: Filtres = { recherche: '', etats: [], genres: [] };

function lireFiltres(): Filtres {
  try {
    return { ...SANS_FILTRE, ...JSON.parse(sessionStorage.getItem(CLE_FILTRES) ?? '{}') };
  } catch {
    return SANS_FILTRE;
  }
}

/** Adresse de l'éditeur : éditeur de blocs pour un programme, éditeur de graphe sinon. */
export const lienEditeur = (a: Pick<FicheAut, 'id' | 'genre'>) =>
  a.genre === 'programme' ? `/programmes?id=${encodeURIComponent(a.id)}` : `#/automatisme/${encodeURIComponent(a.id)}`;

function ouvrirEditeur(a: Pick<FicheAut, 'id' | 'genre'>) {
  if (a.genre === 'programme') window.location.href = lienEditeur(a);
  else aller(lienEditeur(a));
}

/** Minuscules sans accents : « présence » se trouve en tapant « presence ». */
const plat = (t: string) => t.normalize('NFD').replace(/[\u0300-\u036f]/g, '').toLowerCase();

export function listeEchecs(tests?: ResultatTest[]) {
  const e = (tests ?? []).filter((t) => !t.ok);
  if (!e.length) return null;
  return (
    <ul className="hr-liste-echecs">
      {e.map((t) => (
        <li key={t.nom}>
          <b>{t.nom}</b> : {t.erreur}
        </li>
      ))}
    </ul>
  );
}

/** Ce qu'implique le passage d'une règle prioritaire dans chaque état. */
const EFFET_PRIORITAIRE: Record<EtatAut, string> = {
  actif:
    'Ses décisions et commandes deviennent celles qui s’appliquent : energy-manager les suit pour les appareils dont son interrupteur est sur « automatismes ».',
  observation:
    'Elle continue de calculer et de publier ses décisions, marquées « observation » : energy-manager ne les applique pas et garde ses propres règles.',
  inactif:
    'Elle ne tourne plus et ne publie plus de décision : energy-manager reprend ses propres règles une fois la dernière décision périmée.',
};

/** Rejeu d'un graphe enregistré sur les derniers jours : ce qu'il aurait fait (rien n'est envoyé). */
export const ApercuRejeu: React.FC<{ id: string; jours?: number }> = ({ id, jours = 7 }) => {
  const [r, setR] = useState<ResultatRejeu | null>(null);
  const [err, setErr] = useState<string | null>(null);
  useEffect(() => {
    let vivant = true;
    api.rejeu({ id, jours }).then(
      (x) => vivant && setR(x),
      (e) => vivant && setErr((e as Error).message),
    );
    return () => {
      vivant = false;
    };
  }, [id, jours]);
  if (err) return <Alert type="warning" showIcon message={`Rejeu impossible : ${err}`} />;
  if (!r)
    return (
      <Spin tip={`Rejeu des ${jours} derniers jours…`}>
        <div style={{ height: 64 }} />
      </Spin>
    );
  const a = r.actions;
  const decl = Object.entries(r.declenchements)
    .map(([k, n]) => `${n} ${k}`)
    .join(', ');
  return (
    <Space direction="vertical" size={6} style={{ width: '100%' }}>
      <Typography.Text>
        Rejeu {r.periode.texte} : {r.evaluations} évaluation(s){decl ? ` (${decl})` : ''}.
      </Typography.Text>
      <Typography.Text strong>
        {a.envoyees} commande(s) auraient été envoyées
        {a.refusees ? `, ${a.refusees} refusée(s) par un garde-fou` : ''}
        {a.max_par_heure ? ` ; au plus ${a.max_par_heure.actions} dans l'heure (${a.max_par_heure.heure})` : ''}.
      </Typography.Text>
      {a.par_jour.length > 0 && (
        <Typography.Text type="secondary" className="hr-petit">
          Par jour : {a.par_jour.map((j) => `${j.jour.slice(8, 10)}/${j.jour.slice(5, 7)} ${j.actions}`).join(' · ')}
        </Typography.Text>
      )}
      {a.liste.length > 0 && (
        <ul className="hr-liste hr-petit">
          {a.liste.slice(0, 8).map((x, i) => (
            <li key={i}>
              {x.quand} — {x.objet} : {x.action} ({x.decision})
            </li>
          ))}
          {a.total > 8 && <li>… {a.total - 8} de plus</li>}
        </ul>
      )}
      {r.notifications.total > 0 && <Typography.Text>{r.notifications.total} notification(s).</Typography.Text>}
      {r.suspension && <Alert type="error" showIcon message={`${r.suspension.quand} : ${r.suspension.raison}`} />}
      {r.erreurs.total > 0 && <Alert type="error" showIcon message={`${r.erreurs.total} erreur(s) d'évaluation : ${r.erreurs.premieres[0]}`} />}
      {r.objets_partages.map((o) => (
        <Alert
          key={o.id}
          type="info"
          showIcon
          message={`Objets aussi utilisés par « ${o.nom} » (${o.etat}${o.prioritaire ? ', prioritaire' : ''}) : ${o.objets.join(', ')}`}
        />
      ))}
      <Typography.Text type="secondary" className="hr-petit">
        Données : {r.couverture.map((c) => `${c.role} — ${c.source}${c.remarque ? ` (${c.remarque})` : ''}`).join(' ; ')}
      </Typography.Text>
      {r.avertissements.map((w, i) => (
        <Typography.Text key={i} type="secondary" className="hr-petit">
          ⚠ {w}
        </Typography.Text>
      ))}
    </Space>
  );
};

/** Demande et explication d'un brouillon de l'IA. */
const TexteBrouillon: React.FC<{ b: Brouillon }> = ({ b }) => (
  <Space direction="vertical" size={2}>
    <span>
      <b>Demande :</b> {b.demande}
    </span>
    {b.explication && (
      <span>
        <b>Explication :</b> {b.explication}
      </span>
    )}
    {b.cree_ms > 0 && <span className="hr-petit">Rédigé par l’IA le {date(b.cree_ms)}</span>}
  </Space>
);

/** Bascule d'état, avec confirmation avant « actif » (les commandes partent pour de vrai) et
 *  avant tout changement d'une règle prioritaire. Un brouillon de l'IA ne s'active qu'ici,
 *  après lecture de sa demande et de son rejeu. */
export function useChangerEtat(apres: () => void) {
  const { message, modal } = App.useApp();
  return useCallback(
    (a: { id: string; nom: string; prioritaire?: boolean; brouillon?: Brouillon | null; genre?: string }, etat: EtatAut) => {
      const faire = async () => {
        try {
          await api.changerEtat(a.id, etat);
          message.success(`« ${a.nom} » : ${etat}`);
        } catch (e) {
          const err = e as ErreurApi;
          modal.error({
            title: `État non changé : ${err.message}`,
            content: listeEchecs(err.details?.tests),
            width: 640,
          });
        }
        apres();
      };
      if (a.brouillon && etat === 'actif') {
        modal.confirm({
          title: `Activer le brouillon de l’IA « ${a.nom} » ?`,
          width: 720,
          content: (
            <Space direction="vertical" size={10} style={{ width: '100%' }}>
              <TexteBrouillon b={a.brouillon} />
              {a.genre === 'programme' ? (
                <Alert type="info" showIcon message="Programme Logic-Mesh : pas encore de rejeu ; relire son journal en observation avant de l’activer." />
              ) : (
                <ApercuRejeu id={a.id} />
              )}
              <Typography.Text>Ses commandes seront réellement envoyées aux appareils ; les garde-fous restent appliqués.</Typography.Text>
            </Space>
          ),
          okText: 'Activer le brouillon',
          cancelText: 'Annuler',
          onOk: faire,
        });
      } else if (a.prioritaire) {
        modal.confirm({
          title: `Règle prioritaire : passer « ${a.nom} » en ${etat} ?`,
          content: EFFET_PRIORITAIRE[etat],
          okText: `Passer en ${etat}`,
          okButtonProps: { danger: true },
          cancelText: 'Annuler',
          onOk: faire,
        });
      } else if (etat === 'actif') {
        modal.confirm({
          title: `Passer « ${a.nom} » en actif ?`,
          content:
            'Ses commandes seront réellement envoyées aux appareils (lampes, prises). Les garde-fous restent appliqués, et tous ses tests doivent réussir.',
          okText: 'Passer en actif',
          cancelText: 'Annuler',
          onOk: faire,
        });
      } else {
        faire();
      }
    },
    [message, modal, apres],
  );
}

const Creation: React.FC<{
  ouvert: boolean;
  fermer: () => void;
  existants: string[];
  source?: Contenu | null;
  /** Nouveau programme Logic-Mesh vide (sinon : graphe, d'après un modèle). */
  programme?: boolean;
}> = ({ ouvert, fermer, existants, source, programme }) => {
  const { message } = App.useApp();
  const [form] = Form.useForm();
  const [idTouche, setIdTouche] = useState(false);
  const [enCours, setEnCours] = useState(false);
  const modeleId = Form.useWatch('modele', form) ?? 'vide';
  const liste = programme ? MODELES_PROGRAMMES : MODELES;
  const modele = liste.find((m) => m.id === modeleId) ?? liste[0];

  // La liste est relue toutes les 10 s : `existants` change alors d'identité. Le formulaire
  // n'est remis à zéro qu'à l'ouverture, jamais pendant la saisie.
  const existantsRef = useRef(existants);
  existantsRef.current = existants;
  useEffect(() => {
    if (!ouvert) return;
    setIdTouche(false);
    form.resetFields();
    if (source) {
      const nom = `${source.santuario.nom} (copie)`;
      form.setFieldsValue({ nom, id: idLibre(slug(source.santuario.id), existantsRef.current) });
    }
  }, [ouvert, source, form]);

  const creer = async () => {
    const v = await form.validateFields();
    setEnCours(true);
    try {
      let contenu: Contenu;
      if (source) {
        contenu = JSON.parse(JSON.stringify(source));
        contenu.santuario = { ...contenu.santuario, id: v.id, nom: v.nom, etat: 'observation' };
        if (contenu.programme) contenu.programme = renouvelerUuids(contenu.programme);
      } else {
        const objets: Record<string, string> = {};
        for (const r of modele.roles) objets[r.role] = v[`role_${r.role}`];
        contenu = modele.creer({ id: v.id, nom: v.nom, objets, canal: v.canal, touche: v.touche || undefined });
      }
      const r = await api.creer(contenu);
      const echecs = r.tests.filter((t) => !t.ok).length;
      message.success(`« ${v.nom} » créé en observation${echecs ? `, ${echecs} test(s) en échec` : ''}`);
      fermer();
      ouvrirEditeur({ id: v.id, genre: contenu.programme ? 'programme' : 'graphe' });
    } catch (e) {
      message.error(`Création impossible : ${(e as Error).message}`);
    } finally {
      setEnCours(false);
    }
  };

  return (
    <Modal
      open={ouvert}
      onCancel={fermer}
      onOk={creer}
      confirmLoading={enCours}
      okText="Créer"
      cancelText="Annuler"
      title={
        source ? `Dupliquer « ${source.santuario.nom} »` : programme ? 'Nouveau programme Logic-Mesh' : 'Nouveau graphe de décision'
      }
      width={620}
      destroyOnClose
    >
      <Form
        form={form}
        layout="vertical"
        initialValues={{ modele: 'vide', canal: 1, touche: 0 }}
        onValuesChange={(c) => {
          if ('nom' in c && !idTouche) form.setFieldsValue({ id: idLibre(slug(c.nom ?? ''), existants) });
          if ('id' in c) setIdTouche(true);
        }}
      >
        <Form.Item name="nom" label="Nom" rules={[{ required: true, message: 'Nom obligatoire' }]}>
          <Input placeholder="Molette B2, canal 1 → cuisine" autoFocus />
        </Form.Item>
        <Form.Item
          name="id"
          label="Identifiant (nom du fichier, ne change plus ensuite)"
          rules={[
            { required: true, message: 'Identifiant obligatoire' },
            { pattern: ID_VALIDE, message: 'a-z, 0-9, - et _ ; 64 caractères au plus' },
            {
              validator: async (_, v) => {
                if (existants.includes(v)) throw new Error('Cet identifiant existe déjà');
              },
            },
          ]}
        >
          <Input />
        </Form.Item>
        {!source && (
          <>
            <Form.Item name="modele" label="Modèle">
              <Radio.Group>
                <Space direction="vertical">
                  {liste.map((m) => (
                    <Radio key={m.id} value={m.id}>
                      <b>{m.nom}</b>{' '}
                      <Typography.Text type="secondary" className="hr-petit">
                        {m.description}
                      </Typography.Text>
                    </Radio>
                  ))}
                </Space>
              </Radio.Group>
            </Form.Item>
            {modele.roles.map((r) => (
              <Form.Item
                key={`${modele.id}-${r.role}`}
                name={`role_${r.role}`}
                label={`${r.libelle} (rôle « ${r.role} »)`}
                rules={[{ required: true, message: 'Choisir un objet' }]}
              >
                <SelecteurObjet genres={r.genre.split('|')} molette={r.molette} />
              </Form.Item>
            ))}
            {modele.canal && (
              <Form.Item name="canal" label="Canal de la molette">
                <Select options={[1, 2, 3].map((c) => ({ value: c, label: `Canal ${c}` }))} style={{ width: 140 }} />
              </Form.Item>
            )}
            {modele.touche && (
              <Form.Item name="touche" label="Touche du bouton">
                <Select
                  options={[
                    { value: 0, label: 'Toutes les touches' },
                    ...[1, 2, 3, 4, 5].map((t) => ({ value: t, label: `Touche ${t}` })),
                  ]}
                  style={{ width: 200 }}
                />
              </Form.Item>
            )}
          </>
        )}
        <Typography.Text type="secondary">
          L’automatisme est créé <b>en observation</b> : il tourne et journalise, sans rien envoyer.
          {programme && !source && ' L’éditeur de blocs s’ouvre ensuite.'}
        </Typography.Text>
      </Form>
    </Modal>
  );
};

const TEXTE_ONGLET: Record<OngletAut, React.ReactNode> = {
  graphes: (
    <>
      Un graphe de décision GoRules (tables de décision, expressions) et ses réglages : rôles, déclencheurs, tests.
      Le nom ouvre l’éditeur de graphe.
    </>
  ),
  programmes: (
    <>
      Un programme Logic-Mesh : des blocs reliés (comparaisons, minuteries, commandes, affichages) qui tournent en
      continu sur le moteur. Le nom ouvre l’éditeur de blocs ; <SettingOutlined /> ouvre réglages, versions et
      tests.
    </>
  ),
};

export const Automatismes: React.FC<{ onglet?: OngletAut }> = ({ onglet: ongletRoute }) => {
  const { message } = App.useApp();
  const { parId, lieux } = useCatalogue();
  const [liste, setListe] = useState<ListeAut>({ automatismes: [], erreurs: [] });
  const [charge, setCharge] = useState(true);
  const [creation, setCreation] = useState(false);
  const [source, setSource] = useState<Contenu | null>(null);
  const [filtres, setFiltres] = useState<Filtres>(lireFiltres);
  const filtrer = (f: Partial<Filtres>) => setFiltres((x) => ({ ...x, ...f }));

  useEffect(() => {
    sessionStorage.setItem(CLE_FILTRES, JSON.stringify(filtres));
  }, [filtres]);

  // Onglet : celui de l'adresse, sinon le dernier ouvert pendant la session.
  const onglet: OngletAut = ongletRoute ?? filtres.onglet ?? 'graphes';
  useEffect(() => {
    if (ongletRoute) setFiltres((x) => (x.onglet === ongletRoute ? x : { ...x, onglet: ongletRoute }));
  }, [ongletRoute]);
  const estProgramme = (a: FicheAut) => a.genre === 'programme';

  const objetsDe = useCallback(
    (a: FicheAut): Objet[] => Object.values(a.objets).flatMap((id) => (parId[id] ? [parId[id]] : [])),
    [parId],
  );

  // Texte cherché : nom, identifiant, description, rôles, objets (nom et identifiant), déclencheurs.
  const lignes = useMemo(() => {
    // Plusieurs mots : tous doivent se trouver, dans n'importe quel ordre.
    const mots = plat(filtres.recherche).split(/\s+/).filter(Boolean);
    return liste.automatismes.filter((a) => {
      if (filtres.etats.length && !filtres.etats.includes(a.etat)) return false;
      const os = objetsDe(a);
      if (filtres.genres.length && !os.some((o) => filtres.genres.includes(o.genre))) return false;
      if (filtres.lieu) {
        const l = filtres.lieu;
        const dans = l === '__aucun' ? !os.some((o) => o.etat.lieu) : os.some((o) => o.etat.lieu === l || o.etat.etage === l);
        if (!dans) return false;
      }
      if (!mots.length) return true;
      const texte = [
        a.nom,
        a.id,
        a.description ?? '',
        a.prioritaire ? 'prioritaire' : '',
        ...Object.entries(a.objets).map(([r, id]) => `${r} ${id} ${parId[id]?.nom ?? ''}`),
        ...a.declencheurs.map(resumeDeclencheur),
      ].join(' ');
      const t = plat(texte);
      return mots.every((m) => t.includes(m));
    });
  }, [liste.automatismes, filtres, objetsDe, parId]);

  const genresPresents = useMemo(
    () => Array.from(new Set(liste.automatismes.flatMap((a) => objetsDe(a).map((o) => o.genre)))).sort(),
    [liste.automatismes, objetsDe],
  );
  const filtre = filtres.recherche.trim() !== '' || filtres.etats.length > 0 || filtres.genres.length > 0 || !!filtres.lieu;
  const programmes = onglet === 'programmes';
  // Règles prioritaires en tête, puis l'ordre des identifiants.
  const visibles = lignes
    .filter((a) => estProgramme(a) === programmes)
    .sort((a, b) => Number(!!b.prioritaire) - Number(!!a.prioritaire));
  const total = liste.automatismes.filter((a) => estProgramme(a) === programmes).length;
  const nombre = (p: boolean) => lignes.filter((a) => estProgramme(a) === p).length;

  const lire = useCallback(async () => {
    try {
      setListe(await api.automatismes());
    } catch (e) {
      message.error(`Liste : ${(e as Error).message}`);
    } finally {
      setCharge(false);
    }
  }, [message]);

  useEffect(() => {
    lire();
    const t = setInterval(lire, 10_000);
    return () => clearInterval(t);
  }, [lire]);

  const changerEtat = useChangerEtat(lire);
  const [rejeu, setRejeu] = useState<FicheAut | null>(null);

  const relire = async () => {
    try {
      const r = await api.relire();
      message.success(`${r.automatismes} automatisme(s) relu(s)${r.erreurs.length ? `, ${r.erreurs.length} fichier(s) en erreur` : ''}`);
    } catch (e) {
      message.error(`Relecture : ${(e as Error).message}`);
    }
    lire();
  };

  const supprimer = async (a: FicheAut) => {
    try {
      await api.supprimer(a.id);
      message.success(`« ${a.nom} » mis à la corbeille`);
    } catch (e) {
      message.error(`Suppression : ${(e as Error).message}`);
    }
    lire();
  };

  const dupliquer = async (a: FicheAut) => {
    try {
      setSource(await api.lire(a.id));
      setCreation(true);
    } catch (e) {
      message.error((e as Error).message);
    }
  };

  const nomRole = (a: FicheAut, role: string) => {
    const id = a.objets[role] ?? (role.includes(':') ? role : undefined);
    return id ? libelleObjet(parId[id], id) : role;
  };

  return (
    <div className="hr-cadre">
      <Space className="hr-titre-ligne" wrap>
        <Typography.Title level={4} style={{ margin: 0 }}>
          Automatismes
        </Typography.Title>
        <Button
          type="primary"
          icon={<PlusOutlined />}
          onClick={() => {
            setSource(null);
            setCreation(true);
          }}
        >
          {programmes ? 'Nouveau programme' : 'Nouveau graphe'}
        </Button>
        <Tooltip title="Relire les fichiers de /var/lib/home-rules/automatismes (après une modification à la main)">
          <Button icon={<SyncOutlined />} onClick={relire}>
            Relire les fichiers
          </Button>
        </Tooltip>
      </Space>
      <Tabs
        className="hr-onglets-automatismes"
        activeKey={onglet}
        onChange={(k) => {
          filtrer({ onglet: k as OngletAut });
          aller(`#/automatismes?onglet=${k}`);
        }}
        items={[
          { key: 'graphes', label: `Graphes et tables de décision (${nombre(false)})` },
          { key: 'programmes', label: `Programmes Logic-Mesh (${nombre(true)})` },
        ]}
      />
      <Typography.Paragraph type="secondary">
        {TEXTE_ONGLET[onglet]} <b>Inactif</b> : ne tourne pas. <b>Observation</b> : tourne et journalise ce qu’il
        ferait, sans rien envoyer. <b>Actif</b> : envoie ses commandes (tous ses tests doivent réussir).
      </Typography.Paragraph>
      {liste.erreurs.length > 0 && (
        <Alert
          type="error"
          showIcon
          className="hr-barre"
          message="Fichiers non chargés"
          description={
            <ul className="hr-liste-echecs">
              {liste.erreurs.map((e) => (
                <li key={e.fichier}>
                  <code>{e.fichier}</code> : {e.erreur}
                </li>
              ))}
            </ul>
          }
        />
      )}
      <Space wrap className="hr-barre hr-recherche-automatismes">
        <Input.Search
          placeholder="Nom, identifiant, objet…"
          allowClear
          value={filtres.recherche}
          onChange={(e) => filtrer({ recherche: e.target.value })}
          style={{ width: 240 }}
        />
        <Select<EtatAut[]>
          mode="multiple"
          allowClear
          placeholder="Tous les états"
          style={{ minWidth: 200 }}
          value={filtres.etats}
          onChange={(etats) => filtrer({ etats })}
          options={(['actif', 'observation', 'inactif'] as EtatAut[]).map((e) => ({ value: e, label: e }))}
        />
        <Select<string[]>
          mode="multiple"
          allowClear
          placeholder="Tous les genres d'objets"
          style={{ minWidth: 220 }}
          value={filtres.genres}
          onChange={(genres) => filtrer({ genres })}
          options={genresPresents.map((g) => ({ value: g, label: `${genre(g).icone} ${GENRES[g]?.nom ?? g}` }))}
        />
        <Select<string>
          allowClear
          placeholder="Tous les lieux"
          style={{ minWidth: 200 }}
          value={filtres.lieu}
          onChange={(lieu) => filtrer({ lieu })}
          options={[
            { value: '__aucun', label: 'Sans lieu' },
            ...[...lieux.etages].sort((a, b) => b.niveau - a.niveau).map((e) => ({ value: e.id, label: `▤ ${e.nom}` })),
            ...lieux.zones.map((z) => ({ value: z.id, label: z.nom })),
          ]}
        />
        <Button icon={<ReloadOutlined />} onClick={lire}>
          Relire
        </Button>
        <Typography.Text type="secondary">
          {visibles.length} {programmes ? 'programme(s)' : 'graphe(s)'}
          {filtre ? ` sur ${total}` : ''}
        </Typography.Text>
        {filtre && (
          <Button type="link" size="small" onClick={() => setFiltres(SANS_FILTRE)}>
            Tout afficher
          </Button>
        )}
      </Space>
      <Table<FicheAut>
        size="middle"
        rowKey="id"
        loading={charge}
        dataSource={visibles}
        locale={{
          emptyText: filtre
            ? 'Aucun automatisme ne correspond aux filtres'
            : programmes
              ? 'Aucun programme'
              : 'Aucun graphe',
        }}
        pagination={false}
        columns={[
          {
            title: 'Automatisme',
            render: (_, a) => (
              <Space direction="vertical" size={0}>
                <span>
                  <a
                    href={lienEditeur(a)}
                    onClick={(e) => {
                      e.preventDefault();
                      ouvrirEditeur(a);
                    }}
                    className="hr-lien-fort"
                  >
                    {a.nom}
                  </a>
                  {a.prioritaire && (
                    <Tooltip title="Règle d’énergie prioritaire : confirmation avant tout changement, alerte Telegram si elle tombe en erreur ou ne publie plus sa décision">
                      <Tag color="volcano" style={{ marginLeft: 8 }}>
                        prioritaire
                      </Tag>
                    </Tooltip>
                  )}
                  {a.brouillon && (
                    <Tooltip title={<TexteBrouillon b={a.brouillon} />}>
                      <Tag color="purple" style={{ marginLeft: 8 }}>
                        brouillon IA
                      </Tag>
                    </Tooltip>
                  )}
                  {a.genre !== 'programme' && (
                    <Button size="small" type="link" onClick={() => setRejeu(a)} style={{ paddingInline: 4 }}>
                      rejouer
                    </Button>
                  )}
                  {a.genre === 'programme' && (
                    <Tooltip title={a.charge ? 'Chargé sur le moteur Logic-Mesh' : 'Non chargé sur le moteur Logic-Mesh'}>
                      <Tag color={a.charge ? 'geekblue' : 'default'} style={{ marginLeft: 8 }}>
                        {a.charge ? 'chargé' : 'non chargé'}
                      </Tag>
                    </Tooltip>
                  )}
                </span>
                <Typography.Text type="secondary" className="hr-petit">
                  {a.id}
                </Typography.Text>
                {a.description && (
                  <Typography.Text type="secondary" className="hr-petit" ellipsis={{ tooltip: a.description }} style={{ maxWidth: 380 }}>
                    {a.description}
                  </Typography.Text>
                )}
              </Space>
            ),
          },
          {
            title: 'État',
            width: 290,
            render: (_, a) => (
              <Space direction="vertical" size={2}>
                <Segmented<EtatAut>
                  size="small"
                  value={a.etat}
                  onChange={(v) => changerEtat(a, v)}
                  options={[
                    { value: 'inactif', label: 'inactif' },
                    { value: 'observation', label: 'observation' },
                    { value: 'actif', label: 'actif' },
                  ]}
                />
                {a.suspendu && (
                  <Tooltip title="Suspendu par le garde-fou de débit ; une bascule d’état le relance.">
                    <Tag color="red">suspendu : {a.suspendu}</Tag>
                  </Tooltip>
                )}
              </Space>
            ),
          },
          {
            title: 'Déclencheurs',
            hidden: programmes,
            render: (_, a) =>
              a.declencheurs.length ? (
                <ul className="hr-liste">
                  {a.declencheurs.map((d, i) => (
                    <li key={i}>{resumeDeclencheur(d)}</li>
                  ))}
                </ul>
              ) : (
                <Typography.Text type="secondary">aucun</Typography.Text>
              ),
          },
          {
            title: 'Objets',
            render: (_, a) => (
              <Space size={[0, 4]} wrap>
                {Object.keys(a.objets).map((r) => (
                  <Tooltip key={r} title={`rôle « ${r} » → ${a.objets[r]}`}>
                    <Tag>
                      {r} : {nomRole(a, r)}
                    </Tag>
                  </Tooltip>
                ))}
              </Space>
            ),
          },
          {
            title: 'Activité',
            width: 190,
            render: (_, a) => (
              <Space direction="vertical" size={0}>
                <Tooltip title={date(a.dernier_ms)}>
                  <span>dernier : {depuis(a.dernier_ms)}</span>
                </Tooltip>
                <Typography.Text type="secondary" className="hr-petit">
                  {a.evaluations} évaluation(s) depuis le démarrage · {a.tests} test(s)
                  {a.minuteries.length ? ` · ${a.minuteries.length} minuterie(s)` : ''}
                </Typography.Text>
                {a.derniere_erreur && (
                  <Typography.Text type="danger" className="hr-petit" ellipsis={{ tooltip: a.derniere_erreur }}>
                    {a.derniere_erreur}
                  </Typography.Text>
                )}
              </Space>
            ),
          },
          {
            title: '',
            width: 150,
            render: (_, a) => (
              <Space size={0}>
                {estProgramme(a) && (
                  <Tooltip title="Réglages, versions et tests">
                    <Button
                      type="text"
                      icon={<SettingOutlined />}
                      onClick={() => aller(`#/automatisme/${encodeURIComponent(a.id)}`)}
                    />
                  </Tooltip>
                )}
                <Tooltip title="Journal">
                  <Button type="text" onClick={() => aller(`#/journal?automatisme=${encodeURIComponent(a.id)}`)}>
                    📋
                  </Button>
                </Tooltip>
                <Tooltip title="Dupliquer">
                  <Button type="text" icon={<CopyOutlined />} onClick={() => dupliquer(a)} />
                </Tooltip>
                <Popconfirm
                  title={`Mettre « ${a.nom} » à la corbeille ?`}
                  description="Le fichier est déplacé dans automatismes/corbeille/ ; ses versions restent dans la base."
                  onConfirm={() => supprimer(a)}
                  okText="Corbeille"
                  cancelText="Annuler"
                >
                  <Button type="text" danger icon={<DeleteOutlined />} />
                </Popconfirm>
              </Space>
            ),
          },
        ]}
      />
      <Creation
        ouvert={creation}
        fermer={() => setCreation(false)}
        existants={liste.automatismes.map((a) => a.id)}
        source={source}
        programme={programmes}
      />
      <Modal
        open={!!rejeu}
        title={rejeu ? `Rejeu de « ${rejeu.nom} » sur 7 jours` : ''}
        onCancel={() => setRejeu(null)}
        footer={null}
        width={720}
        destroyOnClose
      >
        {rejeu && <ApercuRejeu id={rejeu.id} />}
      </Modal>
    </div>
  );
};
