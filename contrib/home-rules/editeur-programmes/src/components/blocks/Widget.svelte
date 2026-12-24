<script lang="ts" module>
  /** Historique des courbes, par bloc et par série : celui du service (24 h, chargé une fois),
   *  puis les valeurs relues tant que la page est ouverte. */
  const historiques = new Map<string, { t: number; v: number }[][]>();
  const charges = new Set<string>();
  const GARDE_MS = 24 * 3_600_000;
</script>

<script lang="ts">
  import { onDestroy } from 'svelte';
  import { Settings2 } from '@lucide/svelte';
  import { toast } from 'svelte-sonner';
  import type { Block } from '#lib/Block.js';
  import { model } from '#lib/model.svelte.js';
  import { api, idDuProgramme } from '#lib/Api.js';
  import { nombreDe, REGLAGES, vraiDe } from '#lib/Widgets.js';
  import { liste } from '#lib/Catalogue.js';

  interface Props {
    block: Block;
  }

  let { block }: Props = $props();

  const genre = $derived(block.widget?.kind ?? block.desc.name);
  const config = $derived((block.widget?.config ?? {}) as Record<string, unknown>);
  const texteDe = (k: string) => (typeof config[k] === 'string' ? (config[k] as string) : '');
  const nombreConf = (k: string, d: number) => nombreDe(config[k]) ?? d;

  const nombre = new Intl.NumberFormat('fr-FR', { maximumFractionDigits: 2 });
  function afficher(v: unknown): string {
    if (v == null) return '—';
    if (typeof v === 'boolean') return v ? 'vrai' : 'faux';
    const n = nombreDe(v);
    if (n != null && typeof v !== 'string') return nombre.format(n);
    if (typeof v === 'string') return v;
    return JSON.stringify(v);
  }

  // ── Affichages : valeur de l'entrée `in` (reliée) dans le programme en service ──────
  const entree = $derived(block.inputs['in']?.value);
  const series = $derived(
    genre === 'MultiChart'
      ? ['in', 'in1', 'in2', 'in3'].map((n) => block.inputs[n]?.value)
      : [block.inputs['in']?.value],
  );
  const proportion = $derived.by(() => {
    const n = nombreDe(entree);
    const min = nombreConf('min', 0);
    const max = nombreConf('max', 100);
    if (n == null || max === min) return 0;
    return Math.min(1, Math.max(0, (n - min) / (max - min)));
  });

  // Courbes : l'historique du service (24 h), puis un point à chaque valeur reçue (relue
  // toutes les 2 s) ; la durée affichée est un réglage (6 h par défaut).
  let maintenant = $state(Date.now());
  const minuterie = setInterval(() => (maintenant = Date.now()), 2000);
  onDestroy(() => clearInterval(minuterie));
  let points = $state<{ t: number; v: number }[][]>([[], [], [], []]);
  const dureeMs = $derived(Math.min(24, Math.max(0.25, nombreConf('duree_h', 6))) * 3_600_000);
  $effect(() => {
    if (genre !== 'Chart' && genre !== 'MultiChart') return;
    const id = idDuProgramme();
    if (!id || charges.has(block.id)) return;
    charges.add(block.id);
    api
      .courbe(id, block.id)
      .then((r) => {
        const h: { t: number; v: number }[][] = [[], [], [], []];
        for (const p of r.points) {
          for (let i = 0; i < 4; i++) {
            const v = p[i + 1];
            if (typeof v === 'number') h[i].push({ t: p[0] as number, v });
          }
        }
        const vivant = historiques.get(block.id) ?? [[], [], [], []];
        h.forEach((s, i) => {
          const fin = s.length ? s[s.length - 1].t : 0;
          s.push(...vivant[i].filter((x) => x.t > fin));
        });
        historiques.set(block.id, h);
        points = h.map((s) => [...s]);
      })
      .catch(() => charges.delete(block.id));
  });
  $effect(() => {
    if (genre !== 'Chart' && genre !== 'MultiChart') return;
    const t = Date.now();
    const h = historiques.get(block.id) ?? [[], [], [], []];
    series.forEach((v, i) => {
      const n = nombreDe(v);
      if (n == null) return;
      const s = h[i];
      if (!s.length || s[s.length - 1].v !== n || t - s[s.length - 1].t > 10_000) s.push({ t, v: n });
      while (s.length && s[0].t < t - GARDE_MS) s.shift();
    });
    historiques.set(block.id, h);
    points = h.map((s) => [...s]);
  });
  // Points de la durée affichée ; la valeur d'avant le début est reprise au début.
  const visibles = $derived.by(() => {
    const debut = maintenant - dureeMs;
    return points.map((s) => {
      const i = s.findIndex((p) => p.t >= debut);
      if (i < 0) return s.length ? [{ t: debut, v: s[s.length - 1].v }] : [];
      return i > 0 ? [{ t: debut, v: s[i - 1].v }, ...s.slice(i)] : s;
    });
  });

  const COULEURS = ['#2f80ed', '#eb5757', '#27ae60', '#f2994a'];
  const L = 220, H = 90;
  const echelle = $derived.by(() => {
    const tous = visibles.flat();
    if (!tous.length) return null;
    let min = nombreDe(config.min) ?? Math.min(...tous.map((p) => p.v));
    let max = nombreDe(config.max) ?? Math.max(...tous.map((p) => p.v));
    if (max === min) {
      min -= 1;
      max += 1;
    }
    const debut = Math.min(...tous.map((p) => p.t));
    return { min, max, debut, fin: Math.max(maintenant, debut + 1) };
  });
  function trace(s: { t: number; v: number }[]): string {
    const e = echelle;
    if (!e || !s.length) return '';
    const x = (t: number) => ((t - e.debut) / (e.fin - e.debut)) * L;
    const y = (v: number) => H - ((v - e.min) / (e.max - e.min)) * H;
    const pts: string[] = [];
    s.forEach((p, i) => {
      if (i > 0) pts.push(`${x(p.t).toFixed(1)},${y(s[i - 1].v).toFixed(1)}`);
      pts.push(`${x(p.t).toFixed(1)},${y(p.v).toFixed(1)}`);
    });
    pts.push(`${L},${y(s[s.length - 1].v).toFixed(1)}`);
    return pts.join(' ');
  }
  const nomsSeries = $derived((Array.isArray(config.series) ? config.series : []) as string[]);

  // ── Commandes : consigne envoyée au programme en service, gardée comme valeur de départ ──
  const sortie = $derived(block.outputs['out']?.value);
  const courante = $derived(sortie !== undefined && sortie !== null ? sortie : config.value);
  let curseur = $state<number | null>(null);

  async function envoyer(v: unknown) {
    if (model.lectureSeule) return;
    if (genre !== 'Button' && block.widget) {
      block.widget.config = { ...config, value: v };
    }
    if (block.outputs['out']) block.outputs['out'].value = genre === 'Button' ? true : v;
    const id = idDuProgramme();
    if (!id) return;
    try {
      await api.consigne(id, block.id, v);
    } catch (e) {
      const m = e instanceof Error ? e.message : String(e);
      toast.warning(
        /absent du programme/.test(m)
          ? 'Bloc pas encore enregistré : la valeur sera la consigne de départ après « Enregistrer ».'
          : `Consigne non appliquée en service : ${m}`,
      );
    }
  }

  function saisie(e: Event) {
    const t = (e.target as HTMLInputElement).value.trim();
    const n = /^-?\d+([.,]\d+)?$/.test(t) ? Number(t.replace(',', '.')) : undefined;
    if (t !== afficher(courante)) void envoyer(n ?? t);
  }

  // Table : lignes clé → valeur.
  const lignes = $derived(
    Object.entries((courante && typeof courante === 'object' ? courante : {}) as Record<string, unknown>),
  );
  function valeurTable(t: string): unknown {
    const s = t.trim();
    if (/^(vrai|true)$/i.test(s)) return true;
    if (/^(faux|false)$/i.test(s)) return false;
    return /^-?\d+([.,]\d+)?$/.test(s) ? Number(s.replace(',', '.')) : s;
  }
  function changerTable(ancienne: string | null, cle: string, valeur: string) {
    const t: Record<string, unknown> = {};
    for (const [k, v] of lignes) if (k !== ancienne) t[k] = v;
    if (cle.trim()) t[cle.trim()] = valeurTable(valeur);
    void envoyer(t);
  }

  // ── Réglages (dans `editor.widget.config`, hors empreinte) ─────────────────────────────
  let reglage = $state(false);
  function regler(k: string, genreChamp: string, texte: string) {
    if (!block.widget || model.lectureSeule) return;
    const v = genreChamp === 'nombre' ? (texte.trim() === '' ? '' : Number(texte.replace(',', '.'))) : texte;
    if (genreChamp === 'nombre' && typeof v === 'number' && Number.isNaN(v)) return;
    block.widget.config = { ...config, [k]: v };
  }
  function nommerSerie(i: number, texte: string) {
    if (!block.widget || model.lectureSeule) return;
    const s = [...nomsSeries];
    while (s.length < 4) s.push('');
    s[i] = texte;
    block.widget.config = { ...config, series: s };
  }
  const champs = $derived(REGLAGES[genre] ?? []);
  const reglable = $derived(champs.length > 0 || genre === 'MultiChart');
</script>

<div class="widget nodrag nopan">
  {#if reglable && !model.lectureSeule}
    <button
      type="button"
      class="widget-reglage"
      title="Réglages de l’affichage"
      onclick={() => (reglage = !reglage)}
    >
      <Settings2 class="h-3 w-3" />
    </button>
  {/if}

  {#if genre === 'Display'}
    {#if texteDe('label')}<div class="widget-libelle">{texteDe('label')}</div>{/if}
    <div class="widget-grand">
      {afficher(entree)}<span class="widget-unite">{texteDe('unit')}</span>
    </div>
  {:else if genre === 'Label'}
    <div class="widget-texte">{afficher(entree)}</div>
  {:else if genre === 'Led'}
    <div class="widget-led">
      <span
        class="led"
        style:background={vraiDe(entree) ? texteDe('color') || '#3ecf6b' : 'transparent'}
        style:border-color={texteDe('color') || '#3ecf6b'}
      ></span>
      <span class="widget-libelle-led">{texteDe('label')}</span>
    </div>
  {:else if genre === 'Gauge'}
    <svg viewBox="0 0 120 70" class="widget-cadran">
      <path d="M10,60 A50,50 0 0 1 110,60" class="cadran-fond" />
      <path
        d="M10,60 A50,50 0 0 1 110,60"
        class="cadran-plein"
        pathLength="100"
        stroke-dasharray={`${proportion * 100} 100`}
      />
      <text x="60" y="56" text-anchor="middle" class="cadran-valeur">
        {afficher(entree)}{texteDe('unit')}
      </text>
      <text x="10" y="69" text-anchor="middle" class="cadran-borne">{nombreConf('min', 0)}</text>
      <text x="110" y="69" text-anchor="middle" class="cadran-borne">{nombreConf('max', 100)}</text>
    </svg>
  {:else if genre === 'Bar'}
    <div class="widget-barre">
      <div class="barre"><div class="barre-niveau" style:height={`${proportion * 100}%`}></div></div>
      <div>
        {#if texteDe('label')}<div class="widget-libelle">{texteDe('label')}</div>{/if}
        <div class="widget-moyen">{afficher(entree)}</div>
        <div class="widget-borne">{nombreConf('min', 0)} … {nombreConf('max', 100)}</div>
      </div>
    </div>
  {:else if genre === 'Chart' || genre === 'MultiChart'}
    <svg viewBox={`0 0 ${L} ${H}`} class="widget-courbe" preserveAspectRatio="none">
      <rect x="0" y="0" width={L} height={H} class="courbe-fond" />
      {#each visibles as s, i (i)}
        {#if s.length}
          <polyline points={trace(s)} fill="none" stroke={COULEURS[i]} stroke-width="1.5" />
        {/if}
      {/each}
    </svg>
    <div class="widget-legende">
      {#if echelle}
        <span>{nombre.format(echelle.min)} … {nombre.format(echelle.max)}</span>
        <span>depuis {new Date(echelle.debut).toLocaleTimeString('fr-FR', { hour: '2-digit', minute: '2-digit' })}</span>
      {:else}
        <span>aucune valeur reçue</span>
      {/if}
    </div>
    {#if genre === 'MultiChart'}
      <div class="widget-legende">
        {#each series as v, i (i)}
          {#if v != null || nomsSeries[i]}
            <span style:color={COULEURS[i]}>■ {nomsSeries[i] || (i ? `in${i}` : 'in')} {afficher(v)}</span>
          {/if}
        {/each}
      </div>
    {/if}
  {:else if genre === 'Slider'}
    <div class="widget-curseur">
      <input
        type="range"
        min={nombreConf('min', 0)}
        max={nombreConf('max', 100)}
        step={nombreConf('step', 1)}
        value={nombreDe(courante) ?? nombreConf('min', 0)}
        disabled={model.lectureSeule}
        oninput={(e) => (curseur = Number((e.target as HTMLInputElement).value))}
        onchange={(e) => {
          curseur = null;
          void envoyer(Number((e.target as HTMLInputElement).value));
        }}
      />
      <span class="widget-moyen">{afficher(curseur ?? nombreDe(courante))}{texteDe('unit')}</span>
    </div>
  {:else if genre === 'Input'}
    <input
      type="text"
      class="widget-champ"
      value={courante == null ? '' : afficher(courante)}
      disabled={model.lectureSeule}
      placeholder="valeur"
      onkeydown={(e) => {
        e.stopPropagation();
        if (e.key === 'Enter') (e.target as HTMLInputElement).blur();
      }}
      onblur={saisie}
    />
  {:else if genre === 'Checkbox'}
    <label class="widget-case">
      <input
        type="checkbox"
        checked={vraiDe(courante)}
        disabled={model.lectureSeule}
        onchange={(e) => void envoyer((e.target as HTMLInputElement).checked)}
      />
      {texteDe('label') || (vraiDe(courante) ? 'vrai' : 'faux')}
    </label>
  {:else if genre === 'Button'}
    <button
      type="button"
      class={['widget-bouton', vraiDe(sortie) && 'widget-bouton-actif']}
      disabled={model.lectureSeule}
      onclick={() => void envoyer(true)}
    >
      {texteDe('label') || 'Appuyer'}
    </button>
  {:else if genre === 'ComboBox'}
    <select
      class="widget-champ"
      value={typeof courante === 'string' ? courante : ''}
      disabled={model.lectureSeule}
      onchange={(e) => void envoyer((e.target as HTMLSelectElement).value)}
    >
      <option value="">—</option>
      {#each liste(config.items) as c (c)}
        <option value={c}>{c}</option>
      {/each}
    </select>
  {:else if genre === 'Table'}
    <table class="widget-table">
      <tbody>
        {#each lignes as [k, v] (k)}
          <tr>
            <td>
              <input
                value={k}
                disabled={model.lectureSeule}
                onkeydown={(e) => e.stopPropagation()}
                onchange={(e) => changerTable(k, (e.target as HTMLInputElement).value, afficher(v))}
              />
            </td>
            <td>
              <input
                value={afficher(v)}
                disabled={model.lectureSeule}
                onkeydown={(e) => e.stopPropagation()}
                onchange={(e) => changerTable(k, k, (e.target as HTMLInputElement).value)}
              />
            </td>
          </tr>
        {/each}
        {#if !model.lectureSeule}
          <tr>
            <td>
              <input
                placeholder="clé"
                onkeydown={(e) => e.stopPropagation()}
                onchange={(e) => {
                  const c = (e.target as HTMLInputElement).value;
                  (e.target as HTMLInputElement).value = '';
                  changerTable(null, c, '');
                }}
              />
            </td>
            <td class="widget-borne">nouvelle ligne</td>
          </tr>
        {/if}
      </tbody>
    </table>
  {/if}

  {#if reglage}
    <div class="widget-reglages">
      {#each champs as [k, libelle, g] (k)}
        <label>
          <span>{libelle}</span>
          <input
            type={g === 'couleur' ? 'color' : 'text'}
            value={config[k] == null ? '' : String(config[k])}
            onkeydown={(e) => e.stopPropagation()}
            onchange={(e) => regler(k, g, (e.target as HTMLInputElement).value)}
          />
        </label>
      {/each}
      {#if genre === 'MultiChart'}
        {#each [0, 1, 2, 3] as i (i)}
          <label>
            <span>Nom de {i ? `in${i}` : 'in'}</span>
            <input
              type="text"
              value={nomsSeries[i] ?? ''}
              onkeydown={(e) => e.stopPropagation()}
              onchange={(e) => nommerSerie(i, (e.target as HTMLInputElement).value)}
            />
          </label>
        {/each}
      {/if}
    </div>
  {/if}
</div>

<style>
  .widget {
    position: relative;
    padding: 6px 10px 4px;
    min-width: 150px;
    font-size: 12px;
  }
  .widget-reglage {
    position: absolute;
    top: 2px;
    right: 4px;
    opacity: 0.5;
    background: none;
  }
  .widget-reglage:hover {
    opacity: 1;
  }
  .widget-libelle {
    font-size: 10px;
    text-transform: uppercase;
    letter-spacing: 0.05em;
    opacity: 0.6;
  }
  .widget-grand {
    font-size: 22px;
    font-weight: 600;
    line-height: 1.2;
  }
  .widget-moyen {
    font-size: 14px;
    font-weight: 600;
  }
  .widget-unite {
    font-size: 12px;
    font-weight: 400;
    margin-left: 3px;
    opacity: 0.7;
  }
  .widget-texte {
    font-size: 13px;
    max-width: 16rem;
    overflow-wrap: anywhere;
  }
  .widget-borne {
    font-size: 10px;
    opacity: 0.55;
  }
  .widget-led {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .led {
    width: 18px;
    height: 18px;
    border-radius: 50%;
    border: 2px solid;
  }
  .widget-cadran {
    width: 130px;
  }
  .cadran-fond,
  .cadran-plein {
    fill: none;
    stroke-width: 9;
  }
  .cadran-fond {
    stroke: var(--border);
  }
  .cadran-plein {
    stroke: var(--primary);
  }
  .cadran-valeur {
    font-size: 14px;
    font-weight: 600;
    fill: currentColor;
  }
  .cadran-borne {
    font-size: 8px;
    fill: currentColor;
    opacity: 0.55;
  }
  .widget-barre {
    display: flex;
    gap: 10px;
    align-items: flex-end;
  }
  .barre {
    width: 16px;
    height: 60px;
    border: 1px solid var(--border);
    border-radius: 3px;
    display: flex;
    align-items: flex-end;
  }
  .barre-niveau {
    width: 100%;
    background: var(--primary);
    border-radius: 2px;
  }
  .widget-courbe {
    width: 220px;
    height: 90px;
  }
  .courbe-fond {
    fill: none;
    stroke: var(--border);
  }
  .widget-legende {
    display: flex;
    flex-wrap: wrap;
    justify-content: space-between;
    gap: 6px;
    font-size: 10px;
    opacity: 0.75;
  }
  .widget-curseur {
    display: flex;
    align-items: center;
    gap: 8px;
  }
  .widget-curseur input {
    width: 130px;
  }
  .widget-champ {
    width: 100%;
    border: 1px solid var(--border);
    border-radius: 4px;
    padding: 2px 4px;
    background: var(--background);
  }
  .widget-case {
    display: flex;
    align-items: center;
    gap: 6px;
  }
  .widget-bouton {
    border: 1px solid var(--border);
    border-radius: 6px;
    padding: 3px 14px;
    background: var(--background);
    font-weight: 600;
  }
  .widget-bouton:hover:not(:disabled) {
    background: var(--accent);
  }
  .widget-bouton-actif {
    background: var(--primary);
    color: var(--primary-foreground);
  }
  .widget-table input {
    width: 5.5rem;
    border: 1px solid var(--border);
    border-radius: 3px;
    padding: 0 3px;
    font-size: 11px;
    background: var(--background);
  }
  .widget-reglages {
    margin-top: 6px;
    padding-top: 4px;
    border-top: 1px dashed var(--border);
    display: grid;
    gap: 3px;
  }
  .widget-reglages label {
    display: flex;
    justify-content: space-between;
    gap: 6px;
    align-items: center;
    font-size: 10px;
  }
  .widget-reglages input {
    width: 6.5rem;
    border: 1px solid var(--border);
    border-radius: 3px;
    padding: 0 3px;
    font-size: 11px;
    background: var(--background);
  }
</style>
