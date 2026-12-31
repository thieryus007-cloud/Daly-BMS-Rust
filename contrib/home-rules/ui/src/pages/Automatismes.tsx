import { CopyOutlined, DeleteOutlined, PlusOutlined, ReloadOutlined, SettingOutlined, SyncOutlined } from '@ant-design/icons';
import {
  Alert,
  App,
  Button,
  Checkbox,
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
import { AvecGenre, Icone } from '../composants/Icone';
import { SelecteurLieu } from '../composants/SelecteurLieu';
import { libelleObjet, SelecteurObjet } from '../composants/SelecteurObjet';
import { useCatalogue } from '../contexte';
import { type Modele, MODELES, MODELES_PROGRAMMES, ROLE_LISTE } from '../modeles';
import { COULEUR_ETAT, date, depuis, GENRES, ID_VALIDE, idLibre, renouvelerUuids, resumeDeclencheur, slug } from '../outils';
import type { Besoin, Brouillon, ChangementRejeu, Contenu, EtatAut, EtatBesoin, FicheAut, ListeAut, Objet, ObservationBrouillon, ResultatRejeu, ResultatTest } from '../types';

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

/** Valeur d'une décision rejouée, en une ligne : `{action: "on", target_temp: 20}` → « on · target_temp 20 ». */
function texteValeur(v: unknown): string {
  if (v === null || v === undefined) return '—';
  if (typeof v === 'object' && !Array.isArray(v)) {
    return Object.entries(v as Record<string, unknown>)
      .filter(([, x]) => x !== null && x !== undefined)
      .map(([k, x]) => (k === 'action' || typeof x === 'string' ? String(x) : `${k} ${typeof x === 'object' ? JSON.stringify(x) : String(x)}`))
      .join(' · ');
  }
  return typeof v === 'string' ? v : JSON.stringify(v);
}

/** Changements de valeur d'une décision ou d'un document rejoué (les 12 premiers). */
const ChangementsRejeu: React.FC<{ titre: string; n: number; liste: ChangementRejeu[]; tronquee: boolean }> = ({ titre, n, liste, tronquee }) => {
  const valeurs = liste.filter((x) => x.valeur_changee !== false);
  const raisons = liste.length - valeurs.length;
  return (
    <div>
      <Typography.Text strong>{titre}</Typography.Text>
      <Typography.Text type="secondary" className="hr-petit">
        {' '}
        — {valeurs.length}
        {tronquee ? '+' : ''} changement(s) de valeur{raisons > 0 ? `, ${raisons} de raison seule` : ''}
        {n > liste.length ? ` (${n} en tout)` : ''}
      </Typography.Text>
      {valeurs.length > 0 && (
        <Table
          size="small"
          pagination={false}
          rowKey={(x) => String(x.ts)}
          dataSource={valeurs.slice(0, 12)}
          columns={[
            { title: 'Heure', dataIndex: 'quand', width: 120 },
            { title: 'Valeur', render: (_, x) => texteValeur(x.valeur) },
            { title: 'Raison', render: (_, x) => <span className="hr-petit">{x.raison ?? ''}</span> },
          ]}
          footer={valeurs.length > 12 ? () => <span className="hr-petit">… {valeurs.length - 12} de plus</span> : undefined}
        />
      )}
    </div>
  );
};

/** Rejeu d'un graphe ou d'un programme enregistré sur les derniers jours : ce qu'il aurait fait (rien n'est envoyé). */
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
      <Spin tip={`Rejeu des ${jours} derniers jours (un programme tourne sur une horloge virtuelle : jusqu'à quelques minutes)…`}>
        <div style={{ height: 64 }} />
      </Spin>
    );
  const a = r.actions;
  const decl = Object.entries(r.declenchements ?? {})
    .map(([k, n]) => `${n} ${k}`)
    .join(', ');
  const programme = r.genre === 'programme';
  const erreurs = programme ? r.tables?.erreurs : r.erreurs;
  return (
    <Space direction="vertical" size={6} style={{ width: '100%' }}>
      {programme ? (
        <Typography.Text>
          Rejeu {r.periode.texte} : le programme a tourné sur les valeurs mesurées{r.duree_calcul_s !== undefined ? ` (calcul en ${r.duree_calcul_s} s)` : ''}.
        </Typography.Text>
      ) : (
        <Typography.Text>
          Rejeu {r.periode.texte} : {r.evaluations} évaluation(s){decl ? ` (${decl})` : ''}.
        </Typography.Text>
      )}
      {programme && Object.keys(r.decisions ?? {}).length === 0 && <Typography.Text>Aucune décision publiée.</Typography.Text>}
      {Object.entries(r.decisions ?? {}).map(([appareil, d]) => (
        <ChangementsRejeu key={appareil} titre={`Décision ${appareil}`} n={d.changements} liste={d.liste} tronquee={d.liste_tronquee} />
      ))}
      {Object.entries(r.publications ?? {}).map(([sujet, d]) => (
        <ChangementsRejeu key={sujet} titre={`Document ${sujet}`} n={d.changements} liste={d.liste} tronquee={d.liste_tronquee} />
      ))}
      {(!programme || a.total > 0) && (
        <Typography.Text strong>
          {a.envoyees} commande(s) auraient été envoyées
          {a.refusees ? `, ${a.refusees} refusée(s) par un garde-fou` : ''}
          {a.max_par_heure ? ` ; au plus ${a.max_par_heure.actions} dans l'heure (${a.max_par_heure.heure})` : ''}.
        </Typography.Text>
      )}
      {a.par_jour && a.par_jour.length > 0 && (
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
      {erreurs && erreurs.total > 0 && <Alert type="error" showIcon message={`${erreurs.total} erreur(s) d'évaluation : ${erreurs.premieres[0]}`} />}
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
          <Icone nom="triangle-alert" /> {w}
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

const VERDICT: Record<ObservationBrouillon['verdict'], { couleur: string; texte: string; alerte: 'success' | 'info' | 'warning' }> = {
  pret: { couleur: 'green', texte: 'prêt à activer', alerte: 'success' },
  a_observer: { couleur: 'gold', texte: 'pas encore déclenché', alerte: 'info' },
  a_revoir: { couleur: 'red', texte: 'à revoir', alerte: 'warning' },
};

/** Verdict d'observation d'un brouillon de l'IA (journal depuis sa création). */
const TagObservation: React.FC<{ o?: ObservationBrouillon | null }> = ({ o }) =>
  o ? (
    <Tooltip title={`Observation : ${o.raison}${o.derniere_ms ? ` ; dernière évaluation ${date(o.derniere_ms)}` : ''}`}>
      <Tag color={VERDICT[o.verdict].couleur} style={{ marginLeft: 8 }}>
        {VERDICT[o.verdict].texte}
      </Tag>
    </Tooltip>
  ) : null;

/** Bascule d'état, avec confirmation avant « actif » (les commandes partent pour de vrai) et
 *  avant tout changement d'une règle prioritaire. Un brouillon de l'IA ne s'active qu'ici,
 *  après lecture de sa demande et de son rejeu. */
export function useChangerEtat(apres: () => void) {
  const { message, modal } = App.useApp();
  return useCallback(
    (a: { id: string; nom: string; prioritaire?: boolean; brouillon?: Brouillon | null; genre?: string; observation?: ObservationBrouillon | null }, etat: EtatAut) => {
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
              {a.observation && (
                <Alert type={VERDICT[a.observation.verdict].alerte} showIcon message={`Observation : ${VERDICT[a.observation.verdict].texte}`} description={a.observation.raison} />
              )}
              <ApercuRejeu id={a.id} />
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

type Depart = 'modele' | 'reprendre' | 'besoin';

const ETAT_BESOIN: Record<EtatBesoin, { texte: string; couleur: string }> = {
  possible: { texte: 'possible', couleur: 'green' },
  a_preciser: { texte: 'à préciser', couleur: 'gold' },
  en_observation: { texte: 'en observation', couleur: 'blue' },
  en_essai: { texte: 'en essai', couleur: 'purple' },
  bloque: { texte: 'bloqué', couleur: 'default' },
};

/** Un besoin se crée s'il a un modèle et n'attend ni un essai, ni une information, ni un
 *  brouillon déjà en observation. */
const creable = (b: Besoin) => !!b.modele && (b.etat === 'possible' || b.etat === 'a_preciser');

const Creation: React.FC<{
  ouvert: boolean;
  fermer: () => void;
  existants: string[];
  /** Automatismes en place (pré-liste « Reprendre un automatisme en place »). */
  auts: FicheAut[];
  /** Automatisme à reprendre (bouton « dupliquer » d'une ligne). */
  source?: Contenu | null;
  /** Nouveau programme Logic-Mesh (sinon : graphe ou table de décision). */
  programme?: boolean;
}> = ({ ouvert, fermer, existants, auts, source, programme }) => {
  const { message } = App.useApp();
  const { parId, lieux } = useCatalogue();
  const [form] = Form.useForm();
  const [idTouche, setIdTouche] = useState(false);
  const [enCours, setEnCours] = useState(false);
  const [depart, setDepart] = useState<Depart>('modele');
  const [srcContenu, setSrcContenu] = useState<Contenu | null>(null);
  const [srcCharge, setSrcCharge] = useState(false);
  const [besoins, setBesoins] = useState<Besoin[] | null>(null);
  const [erreurBesoins, setErreurBesoins] = useState<string | null>(null);
  const [besoinId, setBesoinId] = useState<string | undefined>();
  const [exclus, setExclus] = useState<string[]>([]);

  const modeleId = Form.useWatch('modele', form) ?? 'vide';
  const liste = programme ? MODELES_PROGRAMMES : MODELES;
  const proposes = liste.filter((m) => !m.liste);
  const besoin = besoins?.find((b) => b.id === besoinId);
  const modele =
    depart === 'besoin'
      ? MODELES.find((m) => m.id === besoin?.modele)
      : depart === 'modele'
        ? (proposes.find((m) => m.id === modeleId) ?? proposes[0])
        : undefined;
  const candidats = useMemo(
    () =>
      auts
        .filter((a) => (programme ? a.genre === 'programme' : a.genre !== 'programme'))
        .sort((a, b) => a.nom.localeCompare(b.nom, 'fr')),
    [auts, programme],
  );

  // La liste est relue toutes les 10 s : `existants` change alors d'identité. Le formulaire
  // n'est remis à zéro qu'à l'ouverture, jamais pendant la saisie.
  const existantsRef = useRef(existants);
  existantsRef.current = existants;
  const proposerNom = useCallback(
    (nom: string, base?: string) => form.setFieldsValue({ nom, id: idLibre(slug(base ?? nom), existantsRef.current) }),
    [form],
  );

  const appliquerSource = useCallback(
    (c: Contenu) => {
      setSrcContenu(c);
      const v: Record<string, string> = {};
      for (const [r, id] of Object.entries(c.santuario.objets ?? {})) v[`lien_${r}`] = id;
      form.setFieldsValue(v);
      proposerNom(`${c.santuario.nom} (copie)`, c.santuario.id);
      setIdTouche(false);
    },
    [form, proposerNom],
  );

  useEffect(() => {
    if (!ouvert) return;
    setIdTouche(false);
    form.resetFields();
    setBesoinId(undefined);
    setExclus([]);
    if (source) {
      setDepart('reprendre');
      appliquerSource(source);
    } else {
      setDepart('modele');
      setSrcContenu(null);
    }
  }, [ouvert, source, form, appliquerSource]);

  useEffect(() => {
    if (!ouvert || depart !== 'besoin') return;
    setBesoins(null);
    setErreurBesoins(null);
    api
      .besoins()
      .then(setBesoins)
      .catch((e) => setErreurBesoins((e as Error).message));
  }, [ouvert, depart]);

  const choisirSource = async (id: string) => {
    setSrcCharge(true);
    try {
      appliquerSource(await api.lire(id));
    } catch (e) {
      message.error((e as Error).message);
    } finally {
      setSrcCharge(false);
    }
  };

  const choisirBesoin = (b: Besoin) => {
    setBesoinId(b.id);
    setExclus([]);
    const v: Record<string, unknown> = { canal: b.reglages?.canal ?? 1, zone: b.reglages?.zone };
    for (const [r, id] of Object.entries(b.objets ?? {})) if (!ROLE_LISTE.test(r)) v[`role_${r}`] = id;
    form.setFieldsValue(v);
    proposerNom(b.titre);
    setIdTouche(false);
  };

  const creer = async () => {
    const v = await form.validateFields();
    setEnCours(true);
    try {
      let contenu: Contenu;
      if (depart === 'reprendre') {
        if (!srcContenu) throw new Error('choisir l’automatisme à reprendre');
        contenu = JSON.parse(JSON.stringify(srcContenu));
        const objets: Record<string, string> = {};
        for (const r of Object.keys(srcContenu.santuario.objets ?? {})) objets[r] = v[`lien_${r}`];
        const { brouillon: _brouillon, ...meta } = contenu.santuario;
        contenu.santuario = { ...meta, id: v.id, nom: v.nom, etat: 'observation', objets };
        if (contenu.programme) contenu.programme = renouvelerUuids(contenu.programme);
      } else {
        if (!modele) throw new Error(depart === 'besoin' ? 'choisir un besoin' : 'choisir un modèle');
        const objets: Record<string, string> = {};
        let declencheurs = undefined as Besoin['declencheurs'];
        if (depart === 'besoin' && besoin) {
          for (const [r, id] of Object.entries(besoin.objets ?? {})) {
            if (ROLE_LISTE.test(r) && !exclus.includes(r)) objets[r] = id;
          }
          if (modele.liste && !Object.keys(objets).length) throw new Error('aucun appareil choisi');
          declencheurs = besoin.declencheurs?.filter((d) => !('objet' in d) || !exclus.includes(d.objet));
        }
        for (const r of modele.roles) objets[r.role] = v[`role_${r.role}`];
        contenu = modele.creer({
          id: v.id,
          nom: v.nom,
          objets,
          canal: v.canal,
          touche: v.touche || undefined,
          zone: v.zone,
          declencheurs,
        });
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

  const groupes = useMemo(() => {
    const m = new Map<string, Besoin[]>();
    for (const b of besoins ?? []) m.set(b.famille, [...(m.get(b.famille) ?? []), b]);
    return [...m.entries()];
  }, [besoins]);

  const rolesListe = Object.entries(besoin?.objets ?? {}).filter(([r]) => ROLE_LISTE.test(r));

  const champsRoles = (m: Modele) => (
    <>
      {m.roles.map((r) => (
        <Form.Item
          key={`${m.id}-${r.role}`}
          name={`role_${r.role}`}
          label={`${r.libelle} (rôle « ${r.role} »)`}
          rules={[{ required: true, message: 'Choisir un objet' }]}
        >
          <SelecteurObjet genres={r.genre.split('|')} molette={r.molette} />
        </Form.Item>
      ))}
      {m.canal && (
        <Form.Item name="canal" label="Canal de la molette">
          <Select options={[1, 2, 3].map((c) => ({ value: c, label: `Canal ${c}` }))} style={{ width: 140 }} />
        </Form.Item>
      )}
      {m.touche && (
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
      {m.zone && (
        <Form.Item name="zone" label="Étage ou pièce" rules={[{ required: true, message: 'Choisir un lieu' }]}>
          <SelecteurLieu lieux={lieux} etages style={{ width: 260 }} />
        </Form.Item>
      )}
    </>
  );

  return (
    <Modal
      open={ouvert}
      onCancel={fermer}
      onOk={creer}
      confirmLoading={enCours}
      okText="Créer"
      cancelText="Annuler"
      okButtonProps={{ disabled: (depart === 'besoin' && !modele) || (depart === 'reprendre' && !srcContenu) }}
      title={programme ? 'Nouveau programme Logic-Mesh' : 'Nouveau graphe ou table de décision'}
      width={720}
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
        <Form.Item label="Départ">
          <Segmented
            value={depart}
            onChange={(d) => setDepart(d as Depart)}
            options={[
              { value: 'modele', label: 'Modèle' },
              { value: 'reprendre', label: 'Reprendre un automatisme en place' },
              ...(programme ? [] : [{ value: 'besoin', label: 'Besoin proposé' }]),
            ]}
          />
        </Form.Item>

        {depart === 'besoin' && (
          <Form.Item
            label="Besoins d’après les appareils et les automatismes en place (calculés à l’instant)"
            extra="Grisé : un essai, une information ou un brouillon en observation est attendu."
          >
            {erreurBesoins ? (
              <Alert type="error" showIcon message={erreurBesoins} />
            ) : !besoins ? (
              <Spin />
            ) : !besoins.length ? (
              <Typography.Text type="secondary">Aucun besoin : tout est couvert.</Typography.Text>
            ) : (
              <div className="hr-besoins">
                {groupes.map(([famille, bs]) => (
                  <div key={famille} className="hr-besoins__famille">
                    <Typography.Text strong>{famille}</Typography.Text>
                    <Radio.Group
                      value={besoinId}
                      onChange={(e) => {
                        const b = bs.find((x) => x.id === e.target.value);
                        if (b) choisirBesoin(b);
                      }}
                    >
                      <Space direction="vertical" size={2}>
                        {bs.map((b) => (
                          <Radio key={b.id} value={b.id} disabled={!creable(b)}>
                            <b>{b.titre}</b> <Tag color={ETAT_BESOIN[b.etat].couleur}>{ETAT_BESOIN[b.etat].texte}</Tag>
                            <div className="hr-petit hr-besoins__raison">
                              {b.raison}
                              {b.detail && <> — {b.detail}</>}
                              {b.couvert_par.length > 0 && (
                                <> — en place : {b.couvert_par.map((c) => `${c.nom} (${c.etat})`).join(', ')}</>
                              )}
                            </div>
                          </Radio>
                        ))}
                      </Space>
                    </Radio.Group>
                  </div>
                ))}
              </div>
            )}
          </Form.Item>
        )}

        {depart === 'reprendre' && (
          <>
            <Form.Item label="Automatisme à reprendre (ses cas de test parlent des rôles : ils restent valables)">
              <Select
                showSearch
                loading={srcCharge}
                value={srcContenu?.santuario.id}
                onChange={(id) => choisirSource(id)}
                placeholder="Choisir un automatisme ou une table en place"
                optionFilterProp="recherche"
                options={candidats.map((a) => ({
                  value: a.id,
                  recherche: `${a.nom} ${a.id}`.toLowerCase(),
                  label: (
                    <span>
                      {a.nom}{' '}
                      <Typography.Text type="secondary" className="hr-petit">
                        {a.id}
                      </Typography.Text>{' '}
                      <Tag color={COULEUR_ETAT[a.etat]}>{a.etat}</Tag>
                      {a.brouillon && <Tag color="purple">brouillon IA</Tag>}
                    </span>
                  ),
                }))}
                style={{ width: '100%' }}
              />
            </Form.Item>
            {srcContenu &&
              Object.entries(srcContenu.santuario.objets ?? {}).map(([r, id]) => {
                const g = parId[id]?.genre;
                return (
                  <Form.Item
                    key={`lien-${srcContenu.santuario.id}-${r}`}
                    name={`lien_${r}`}
                    label={`Rôle « ${r} »${g ? ` (${GENRES[g]?.nom ?? g})` : ''}`}
                    rules={[{ required: true, message: 'Choisir un objet' }]}
                  >
                    <SelecteurObjet genres={g ? [g] : undefined} />
                  </Form.Item>
                );
              })}
          </>
        )}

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

        {depart === 'modele' && (
          <>
            <Form.Item name="modele" label="Modèle">
              <Radio.Group>
                <Space direction="vertical">
                  {proposes.map((m) => (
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
            {modele && champsRoles(modele)}
          </>
        )}

        {depart === 'besoin' && modele && besoin && (
          <>
            {rolesListe.length > 0 && (
              <Form.Item label="Appareils (décocher ceux à laisser de côté)">
                <Checkbox.Group
                  value={rolesListe.map(([r]) => r).filter((r) => !exclus.includes(r))}
                  onChange={(v) => setExclus(rolesListe.map(([r]) => r).filter((r) => !v.includes(r)))}
                >
                  <Space wrap>
                    {rolesListe.map(([r, id]) => (
                      <Checkbox key={r} value={r}>
                        {libelleObjet(parId[id], id)}
                      </Checkbox>
                    ))}
                  </Space>
                </Checkbox.Group>
              </Form.Item>
            )}
            {champsRoles(modele)}
          </>
        )}

        <Typography.Text type="secondary">
          L’automatisme est créé <b>en observation</b> : il tourne et journalise, sans rien envoyer.
          {programme && depart === 'modele' && ' L’éditeur de blocs s’ouvre ensuite.'}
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
          options={genresPresents.map((g) => ({ value: g, label: <AvecGenre g={g}>{GENRES[g]?.nom ?? g}</AvecGenre> }))}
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
        scroll={{ x: 1180 }}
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
                  {a.brouillon && <TagObservation o={a.observation} />}
                  <Button size="small" type="link" onClick={() => setRejeu(a)} style={{ paddingInline: 4 }}>
                    rejouer
                  </Button>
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
                  <Typography.Text type="secondary" className="hr-petit" ellipsis={{ tooltip: a.description }} style={{ maxWidth: 310 }}>
                    {a.description}
                  </Typography.Text>
                )}
              </Space>
            ),
          },
          {
            title: 'État',
            width: 226,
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
            width: 300,
            render: (_, a) => (
              <Space size={[0, 4]} wrap>
                {Object.keys(a.objets).map((r) => (
                  <Tooltip key={r} title={`rôle « ${r} » → ${a.objets[r]}`}>
                    <Tag className="hr-role-objet">
                      {r} : {nomRole(a, r)}
                    </Tag>
                  </Tooltip>
                ))}
              </Space>
            ),
          },
          {
            title: 'Activité',
            width: 156,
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
            width: 136,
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
                  <Button
                    type="text"
                    aria-label="Journal"
                    icon={<Icone nom="clipboard-list" />}
                    onClick={() => aller(`#/journal?automatisme=${encodeURIComponent(a.id)}`)}
                  />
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
        auts={liste.automatismes}
        source={source}
        programme={programmes}
      />
      <Modal
        open={!!rejeu}
        title={rejeu ? `Rejeu de « ${rejeu.nom} » sur 7 jours` : ''}
        onCancel={() => setRejeu(null)}
        footer={null}
        width={860}
        destroyOnClose
      >
        {rejeu && <ApercuRejeu id={rejeu.id} />}
      </Modal>
    </div>
  );
};
