import type { EChartsOption } from 'echarts';
import { Alert, Card, Descriptions, Empty, Segmented, Space, Spin, Table, Tabs, Tag, Tooltip, Typography } from 'antd';
import React, { useEffect, useMemo, useState } from 'react';

import { api } from '../api';
import { Graphique } from '../composants/Graphique';
import { jeton, useSombre } from '../theme';
import type { CompteRenduOmbre, EtatPlanificateur, NoteQualite, OmbrePlan, PlanEnergie, PrevisionPlan } from '../types';

/** Page Énergie : prévision PV et consommation contre réel (phase 4), plan 48 h en ombre et
 *  comptes rendus (phase 5). Données de santuario-planificateur, relayées par home-rules. Le
 *  plan est publié seulement : rien n'est commandé. */

const heure = (ts: number) => new Date(ts * 1000).toLocaleString('fr-FR', { weekday: 'short', hour: '2-digit', minute: '2-digit' });
const hm = (ts: number) => new Date(ts * 1000).toLocaleTimeString('fr-FR', { hour: '2-digit', minute: '2-digit' });
const date = (ts: number | null | undefined) => (ts ? new Date(ts * 1000).toLocaleString('fr-FR') : '—');
const kw = (w: number | null | undefined) => (w == null ? '—' : `${(w / 1000).toFixed(2)} kW`);
const points = (ts: number[], v: (number | null)[] | undefined) => ts.map((t, i) => [t * 1000, v?.[i] ?? null]);

/** Couleurs des grandeurs, lues au moment du tracé : elles suivent le thème. */
const COULEURS = {
  get pv() { return jeton('--s-solaire'); },
  get pvBande() { return `${jeton('--s-solaire')}2e`; },
  get conso() { return jeton('--s-maison'); },
  get consoBande() { return `${jeton('--s-maison')}26`; },
  get soc() { return jeton('--s-batterie'); },
  get chauffe() { return jeton('--s-eau'); },
  get ecrete() { return jeton('--s-clim'); },
};

function maintenantLigne(): object {
  return {
    symbol: 'none',
    silent: true,
    lineStyle: { type: 'dashed', color: jeton('--s-proc-normal') },
    label: { formatter: 'maintenant', position: 'insideEndTop' },
    data: [{ xAxis: Date.now() }],
  };
}

/** Bande P10-P90 empilée (base invisible + épaisseur). */
function bande(nom: string, ts: number[], p10: (number | null)[], p90: (number | null)[], couleur: string, pile: string) {
  return [
    { name: `${nom} P10`, type: 'line', stack: pile, symbol: 'none', lineStyle: { opacity: 0 }, data: points(ts, p10), tooltip: { show: false } },
    {
      name: `${nom} P10–P90`,
      type: 'line',
      stack: pile,
      symbol: 'none',
      lineStyle: { opacity: 0 },
      areaStyle: { color: couleur },
      data: ts.map((t, i) => [t * 1000, p90[i] != null && p10[i] != null ? (p90[i] as number) - (p10[i] as number) : null]),
      tooltip: { show: false },
    },
  ];
}

const OngletPrevision: React.FC<{ etat: EtatPlanificateur | null }> = ({ etat }) => {
  const [passe, setPasse] = useState(48);
  const [p, setP] = useState<PrevisionPlan | null>(null);
  const [notes, setNotes] = useState<NoteQualite[]>([]);
  const [erreur, setErreur] = useState<string | null>(null);

  useEffect(() => {
    let vivant = true;
    const lire = () =>
      Promise.all([api.planPrevision(passe), api.planQualite(14)])
        .then(([a, b]) => {
          if (!vivant) return;
          setP(a);
          setNotes(b.notes);
          setErreur(null);
        })
        .catch((e) => vivant && setErreur(String(e)));
    lire();
    const t = setInterval(lire, 300_000);
    return () => {
      vivant = false;
      clearInterval(t);
    };
  }, [passe]);

  const sombre = useSombre();
  const option = useMemo<EChartsOption | null>(() => {
    if (!p) return null;
    const f = p.futur;
    const ps = p.passe;
    const series: any[] = [
      ...bande('PV veille', ps.ts, ps.pv_veille.p10, ps.pv_veille.p90, COULEURS.pvBande, 'pvv'),
      { name: 'PV prévu la veille', type: 'line', symbol: 'none', lineStyle: { type: 'dotted', color: COULEURS.pv }, data: points(ps.ts, ps.pv_veille.p50) },
      { name: 'PV réel', type: 'line', symbol: 'none', lineStyle: { width: 2, color: COULEURS.pv }, itemStyle: { color: COULEURS.pv }, data: points(ps.ts, ps.pv_reel), markLine: maintenantLigne() },
      { name: 'Consommation réelle', type: 'line', symbol: 'none', lineStyle: { width: 2, color: COULEURS.conso }, itemStyle: { color: COULEURS.conso }, data: points(ps.ts, ps.conso_reel) },
      { name: 'SOC', type: 'line', symbol: 'none', yAxisIndex: 1, lineStyle: { width: 1, color: COULEURS.soc }, itemStyle: { color: COULEURS.soc }, data: points(ps.ts, ps.soc) },
    ];
    if (f) {
      series.push(
        ...bande('PV prévu', f.ts, f.pv.p10, f.pv.p90, COULEURS.pvBande, 'pvf'),
        { name: 'PV prévu (P50)', type: 'line', symbol: 'none', lineStyle: { type: 'dashed', color: COULEURS.pv }, itemStyle: { color: COULEURS.pv }, data: points(f.ts, f.pv.p50) },
        ...bande('Conso prévue', f.ts, f.conso.p10, f.conso.p90, COULEURS.consoBande, 'cof'),
        { name: 'Consommation prévue (P50)', type: 'line', symbol: 'none', lineStyle: { type: 'dashed', color: COULEURS.conso }, itemStyle: { color: COULEURS.conso }, data: points(f.ts, f.conso.p50) },
      );
    }
    return {
      tooltip: { trigger: 'axis', valueFormatter: (v: any) => (typeof v === 'number' ? `${Math.round(v)}` : '—') },
      legend: { type: 'scroll', top: 0, data: ['PV réel', 'PV prévu la veille', 'PV prévu (P50)', 'Consommation réelle', 'Consommation prévue (P50)', 'SOC'] },
      grid: { left: 56, right: 48, top: 36, bottom: 56 },
      xAxis: { type: 'time' },
      yAxis: [
        { type: 'value', name: 'W', min: 0 },
        { type: 'value', name: 'SOC %', min: 0, max: 100, splitLine: { show: false } },
      ],
      dataZoom: [{ type: 'inside' }, { type: 'slider', height: 18, bottom: 8 }],
      series,
    };
  }, [p, sombre]);

  if (erreur) return <Alert type="warning" showIcon message="Prévision indisponible" description={erreur} />;
  if (!p || !option) return <Spin />;
  const parJour = new Map<string, Record<string, NoteQualite>>();
  for (const n of notes) parJour.set(n.jour, { ...(parJour.get(n.jour) ?? {}), [n.serie]: n });
  const lignes = [...parJour.entries()].map(([jour, s]) => ({ jour, ...s }));
  const note = (n?: NoteQualite) =>
    n ? (
      <Tooltip title={`${n.quarts} quarts d'heure notés · prévu ${n.prevue_kwh.toFixed(1)} kWh · réel ${n.reelle_kwh.toFixed(1)} kWh`}>
        MAE {Math.round(n.mae_w)} W · biais {n.biais_w > 0 ? '+' : ''}
        {Math.round(n.biais_w)} W
      </Tooltip>
    ) : (
      '—'
    );
  return (
    <Space direction="vertical" style={{ width: '100%' }} size="middle">
      <Space wrap>
        <Segmented
          value={passe}
          onChange={(v) => setPasse(Number(v))}
          options={[
            { label: 'Passé 24 h', value: 24 },
            { label: '48 h', value: 48 },
            { label: '7 jours', value: 168 },
          ]}
        />
        {p.futur && (
          <Typography.Text type="secondary" className="hr-petit">
            Prévision émise {date(p.futur.emise_ts)} · bande du PV :{' '}
            {p.futur.bande_pv === 'veille' ? 'erreurs de la prévision de la veille' : "écarts du modèle (en attendant 3 jours de prévisions notées)"}
          </Typography.Text>
        )}
      </Space>
      <Card size="small" title="Production PV et consommation : prévu contre réel">
        <Graphique option={option} hauteur={380} />
      </Card>
      <Card size="small" title="Qualité de la prévision de la veille (quarts d'heure de jour, chargeurs non bridés pour le PV)">
        {lignes.length === 0 ? (
          <Empty description="Première note le lendemain du premier soir (la prévision du lendemain est archivée à 21:00)." />
        ) : (
          <Table
            size="small"
            pagination={false}
            rowKey="jour"
            dataSource={lignes}
            columns={[
              { title: 'Jour', dataIndex: 'jour' },
              { title: 'PV total', render: (_, l: any) => note(l.pv) },
              { title: 'Consommation', render: (_, l: any) => note(l.conso) },
            ]}
          />
        )}
      </Card>
      {etat && (
        <Card size="small" title="Modèles PV (recalés chaque nuit)">
          <Table
            size="small"
            pagination={false}
            rowKey="id"
            dataSource={etat.modeles}
            columns={[
              { title: 'Champ', dataIndex: 'id', render: (id: string) => etat.noms[id] ?? id },
              {
                title: 'Orientation',
                render: (_, m) => (
                  <span>
                    {m.inclinaison}° · azimut {m.azimut > 0 ? '+' : ''}
                    {m.azimut}°{' '}
                    {m.orientation_source === 'saisie' ? (
                      <Tag color="blue">saisie</Tag>
                    ) : m.orientation_source === 'estimee' ? (
                      <Tag>estimée</Tag>
                    ) : (
                      <Tooltip title="En attendant 48 quarts d’heure de jour exploitables (orientation estimée ensuite), ou une orientation saisie dans la configuration">
                        <Tag color="orange">par défaut</Tag>
                      </Tooltip>
                    )}
                  </span>
                ),
              },
              { title: 'Coefficient', dataIndex: 'k', render: (k: number) => `${k} W par W/m²` },
              { title: 'Points', dataIndex: 'points' },
              { title: 'Écart du recalage', dataIndex: 'erreur_relative_pct', render: (e: number) => `${e} %` },
            ]}
          />
        </Card>
      )}
    </Space>
  );
};

const OngletPlan: React.FC = () => {
  const [p, setP] = useState<PlanEnergie | null>(null);
  const [erreur, setErreur] = useState<string | null>(null);
  useEffect(() => {
    let vivant = true;
    const lire = () =>
      api
        .planEnergie()
        .then((x) => vivant && (setP(x), setErreur(null)))
        .catch((e) => vivant && setErreur(String(e)));
    lire();
    const t = setInterval(lire, 300_000);
    return () => {
      vivant = false;
      clearInterval(t);
    };
  }, []);
  const sombre = useSombre();
  const option = useMemo<EChartsOption | null>(() => {
    if (!p?.ts) return null;
    const ts = p.ts;
    const par = p.parametres;
    return {
      tooltip: { trigger: 'axis', valueFormatter: (v: any) => (typeof v === 'number' ? `${Math.round(v)}` : '—') },
      legend: { top: 0 },
      grid: { left: 56, right: 48, top: 36, bottom: 56 },
      xAxis: { type: 'time' },
      yAxis: [
        { type: 'value', name: 'W', min: 0 },
        { type: 'value', name: 'SOC %', min: 0, max: 100, splitLine: { show: false } },
      ],
      dataZoom: [{ type: 'inside' }, { type: 'slider', height: 18, bottom: 8 }],
      series: [
        { name: 'PV prévu', type: 'line', symbol: 'none', lineStyle: { color: COULEURS.pv }, itemStyle: { color: COULEURS.pv }, areaStyle: { color: COULEURS.pvBande }, data: points(ts, p.pv_w) },
        { name: 'Consommation', type: 'line', symbol: 'none', lineStyle: { color: COULEURS.conso }, itemStyle: { color: COULEURS.conso }, data: points(ts, p.conso_w) },
        { name: 'Chauffe-eau planifié', type: 'bar', barWidth: '90%', itemStyle: { color: COULEURS.chauffe }, data: points(ts, p.chauffe_w) },
        { name: 'Écrêté', type: 'bar', barWidth: '90%', itemStyle: { color: COULEURS.ecrete }, data: points(ts, p.ecrete_w) },
        {
          name: 'SOC prévu',
          type: 'line',
          symbol: 'none',
          yAxisIndex: 1,
          lineStyle: { width: 2, color: COULEURS.soc },
          itemStyle: { color: COULEURS.soc },
          data: points(ts, p.soc_pct),
          markLine: par
            ? {
                symbol: 'none',
                silent: true,
                data: [
                  { yAxis: par.reserve_pct, label: { formatter: 'réserve' }, lineStyle: { color: jeton('--s-alarme-critique'), type: 'dashed' } },
                  { yAxis: par.cible_soir_pct, label: { formatter: 'cible du soir' }, lineStyle: { color: COULEURS.soc, type: 'dotted' } },
                ],
              }
            : undefined,
        },
      ],
    };
  }, [p, sombre]);
  if (erreur) return <Alert type="warning" showIcon message="Plan indisponible" description={erreur} />;
  if (!p) return <Spin />;
  if (!p.ts || !p.resume) return <Empty description="Pas encore de plan (il faut une prévision et le SOC)." />;
  const r = p.resume;
  const par = p.parametres;
  // Plages successives d'un même état.
  const plages: { debut: number; fin: number; etat: string; chauffe: boolean }[] = [];
  p.ts.forEach((t, i) => {
    const e = p.etat?.[i] ?? '';
    const der = plages[plages.length - 1];
    if (der && der.etat === e) der.fin = t;
    else plages.push({ debut: t - 900, fin: t, etat: e, chauffe: (p.chauffe_w?.[i] ?? 0) > 0 });
  });
  const couleurEtat: Record<string, string> = {
    Solaire: 'gold',
    Batterie: 'blue',
    Réserve: 'red',
    'Chauffe-eau': 'volcano',
    'Écrêtage évité': 'green',
    Écrêtage: 'purple',
  };
  return (
    <Space direction="vertical" style={{ width: '100%' }} size="middle">
      <Alert
        type="info"
        showIcon
        message="Plan en ombre : publié sur santuario/plan/energie et comparé chaque nuit à ce qui s'est passé. Il ne commande rien ; energy-manager et les automatismes restent seuls à décider."
      />
      <Descriptions size="small" bordered column={{ xs: 1, md: 3 }}>
        <Descriptions.Item label="Émis">{date(p.emis_ts)}</Descriptions.Item>
        <Descriptions.Item label="SOC de départ">{p.soc0} %</Descriptions.Item>
        <Descriptions.Item label="SOC minimal prévu">
          {r.soc_min_pct} % {r.sous_reserve && <Tag color="red">sous la réserve</Tag>}
        </Descriptions.Item>
        <Descriptions.Item label="Chauffe-eau">
          {par && par.chauffe_w > 0
            ? `${par.chauffe_quarts} quarts d'heure par jour à ${kw(par.chauffe_w)} (déjà faits aujourd'hui : ${p.chauffe_faite_quarts ?? 0})`
            : 'non planifié'}
          {r.chauffe_manquante_quarts > 0 && <Tag color="orange">{r.chauffe_manquante_quarts} quart(s) manquant(s)</Tag>}
        </Descriptions.Item>
        <Descriptions.Item label="Lave-linge (départ conseillé)">
          {p.lave_linge && p.lave_linge.length > 0
            ? p.lave_linge.map((f) => (
                <div key={f.debut_ts}>
                  {heure(f.debut_ts)} → {hm(f.fin_ts)} · meilleur {hm(f.depart_ts)} · {Math.round(f.solaire_pct)} % solaire
                </div>
              ))
            : 'pas de conseil'}
        </Descriptions.Item>
        <Descriptions.Item label="Shorai (préchauffage)">
          {p.shorai && p.shorai.length > 0
            ? p.shorai.map((f) => (
                <div key={f.debut_ts}>
                  {heure(f.debut_ts)} → {hm(f.fin_ts)} · {Math.round(f.solaire_pct)} % solaire
                  {f.ecretage_evite_wh > 0 ? ` · ${(f.ecretage_evite_wh / 1000).toFixed(2)} kWh d'écrêtage évité` : ''}
                </div>
              ))
            : 'pas de préchauffage'}
        </Descriptions.Item>
        <Descriptions.Item label="PV écrêté prévu">{r.ecrete_kwh} kWh</Descriptions.Item>
        <Descriptions.Item label="Coût du plan">
          <Tooltip title={`PV écrêté à ${par?.eur_kwh} €/kWh, usure ${par?.usure_eur_kwh} €/kWh traversant, pénalités (réserve, cible du soir, chauffe manquante)`}>
            {r.cout_eur} €
          </Tooltip>
        </Descriptions.Item>
      </Descriptions>
      <Card size="small" title="Plan 48 h">
        <Graphique option={option!} hauteur={380} />
      </Card>
      <Card size="small" title="Frise">
        <Space wrap size={[4, 4]}>
          {plages.map((x) => (
            <Tag key={x.debut} color={couleurEtat[x.etat] ?? 'default'}>
              {heure(x.debut)} → {new Date(x.fin * 1000).toLocaleTimeString('fr-FR', { hour: '2-digit', minute: '2-digit' })} · {x.etat}
            </Tag>
          ))}
        </Space>
      </Card>
    </Space>
  );
};

const OngletOmbre: React.FC = () => {
  const [o, setO] = useState<OmbrePlan | null>(null);
  const [erreur, setErreur] = useState<string | null>(null);
  useEffect(() => {
    api
      .planOmbre(30)
      .then(setO)
      .catch((e) => setErreur(String(e)));
  }, []);
  const sombre = useSombre();
  const option = useMemo<EChartsOption | null>(() => {
    if (!o || o.aujourdhui.ts.length === 0) return null;
    const a = o.aujourdhui;
    return {
      tooltip: { trigger: 'axis' },
      legend: { top: 0 },
      grid: { left: 56, right: 48, top: 36, bottom: 40 },
      xAxis: { type: 'time' },
      yAxis: [
        { type: 'value', name: 'W', min: 0 },
        { type: 'value', name: 'SOC %', min: 0, max: 100, splitLine: { show: false } },
      ],
      series: [
        { name: 'Chauffe planifiée la veille', type: 'bar', barGap: '-100%', itemStyle: { color: 'rgba(217,83,79,0.35)' }, data: points(a.ts, a.chauffe_plan_w) },
        { name: 'Chauffe réelle', type: 'bar', itemStyle: { color: COULEURS.chauffe }, data: points(a.ts, a.chauffe_reelle_w) },
        { name: 'SOC planifié', type: 'line', symbol: 'none', yAxisIndex: 1, lineStyle: { type: 'dashed', color: COULEURS.soc }, data: points(a.ts, a.soc_plan) },
        { name: 'SOC réel', type: 'line', symbol: 'none', yAxisIndex: 1, lineStyle: { width: 2, color: COULEURS.soc }, data: points(a.ts, a.soc_reel), markLine: maintenantLigne() },
      ],
    };
  }, [o, sombre]);
  if (erreur) return <Alert type="warning" showIcon message="Comptes rendus indisponibles" description={erreur} />;
  if (!o) return <Spin />;
  const total = (f: (c: CompteRenduOmbre) => number | null | undefined) => o.jours.reduce((s, c) => s + (f(c) ?? 0), 0);
  return (
    <Space direction="vertical" style={{ width: '100%' }} size="middle">
      <Card size="small" title={`Aujourd'hui (${o.aujourdhui.jour}) : plan publié la veille contre réel`}>
        {option ? <Graphique option={option} hauteur={300} /> : <Empty description="Pas de plan publié hier soir pour aujourd'hui (archive à 21:00)." />}
      </Card>
      <Card size="small" title="Comptes rendus de la nuit (données rejouées, valeur 0,40 €/kWh)">
        {o.jours.length === 0 ? (
          <Empty description="Premier compte rendu la nuit suivant la première journée complète." />
        ) : (
          <>
            <Typography.Paragraph type="secondary" className="hr-petit">
              « Réel » rejoue la chauffe telle qu'elle a eu lieu ; « meilleur » est le plan optimal connaissant la journée (gain maximal) ; « plan publié » applique la chauffe planifiée la veille. Même modèle de batterie pour les trois.
              Sur {o.jours.length} jour(s) : gain maximal {total((c) => c.gain_maximal_eur).toFixed(2)} €, gain du plan publié{' '}
              {total((c) => c.gain_plan_eur).toFixed(2)} €, PV écrêté estimé {total((c) => c.energie.ecrete_estime_kwh).toFixed(1)} kWh (
              {total((c) => c.energie.ecretage_eur).toFixed(2)} €), équivalent réseau {total((c) => c.energie.equivalent_reseau_eur).toFixed(2)} €.
            </Typography.Paragraph>
            <Table
              size="small"
              pagination={false}
              rowKey="jour"
              dataSource={o.jours}
              columns={[
                { title: 'Jour', dataIndex: 'jour' },
                { title: 'PV réel', render: (_, c) => `${c.energie.pv_reel_kwh} kWh` },
                { title: 'Écrêté estimé', render: (_, c) => `${c.energie.ecrete_estime_kwh} kWh` },
                { title: 'Consommation', render: (_, c) => `${c.energie.conso_kwh} kWh (${c.energie.equivalent_reseau_eur} €)` },
                { title: 'Chauffe', render: (_, c) => `${c.energie.chauffe_kwh} kWh` },
                { title: 'Coût réel', render: (_, c) => `${c.reference.cout_eur} €` },
                { title: 'Gain maximal', render: (_, c) => `${c.gain_maximal_eur} €` },
                { title: 'Gain du plan publié', render: (_, c) => (c.gain_plan_eur == null ? '—' : `${c.gain_plan_eur} €`) },
                { title: 'Accord chauffe', render: (_, c) => (c.accord_chauffe_pct == null ? '—' : `${c.accord_chauffe_pct} %`) },
              ]}
            />
          </>
        )}
      </Card>
    </Space>
  );
};

export const Energie: React.FC = () => {
  const [etat, setEtat] = useState<EtatPlanificateur | null>(null);
  const [erreur, setErreur] = useState<string | null>(null);
  useEffect(() => {
    api
      .planEtat()
      .then(setEtat)
      .catch((e) => setErreur(String(e)));
  }, []);
  return (
    <div className="hr-cadre">
      {erreur && <Alert type="warning" showIcon message="santuario-planificateur injoignable" description={erreur} style={{ marginBottom: 12 }} />}
      {etat && (
        <Typography.Paragraph type="secondary" className="hr-petit">
          Planificateur {etat.version} · historique depuis le {date(etat.historique_depuis_ts)} · recalé le {date(etat.recale_ts)} ·{' '}
          {etat.jours_prevision_veille} jour(s) de prévision archivée
          {etat.derniere_erreur && (
            <Tooltip title={etat.derniere_erreur.message}>
              {' '}
              · <Tag color="orange">dernière erreur {date(etat.derniere_erreur.ts)}</Tag>
            </Tooltip>
          )}
        </Typography.Paragraph>
      )}
      <Tabs
        items={[
          { key: 'prevision', label: 'Prévision', children: <OngletPrevision etat={etat} /> },
          { key: 'plan', label: 'Plan 48 h', children: <OngletPlan /> },
          { key: 'ombre', label: 'Ombre et gains', children: <OngletOmbre /> },
        ]}
      />
    </div>
  );
};
