import { useEffect, useState, type CSSProperties } from 'react';
import { ATraiter } from '../composants/ATraiter';
import { Carte } from '../composants/Carte';
import { Chiffre, Jauge } from '../composants/Chiffre';
import { ConseilCarte } from '../composants/ConseilCarte';
import { Entete } from '../composants/Entete';
import { Icone } from '../composants/Icone';
import { Rang } from '../composants/Rang';
import { Segments, useChoix } from '../composants/Segments';
import { Attente, Silhouette } from '../composants/Silhouette';
import { Tuile } from '../composants/Tuile';
import { useMaintenant, usePoint, useSujet } from '../crochets';
import { Coupe } from '../dessins/Coupe';
import { Ruban } from '../dessins/Ruban';
import { age, energie as kwh, hhmm, nombre, puissancePaire, puissanceSignee, temperature, type Paire } from '../format';
import type { Energie, Synthese } from '../types';

const NIVEAUX = { abondante: 'Abondante', suffisante: 'Suffisante', a_economiser: 'À économiser' };
const PERIODES = [['jour', 'Aujourd’hui'], ['48h', '48 h']] as const;
const VUES = [['tout', 'Tout'], ['temperature', 'Température'], ['lumieres', 'Lumières']] as const;
const RESUMES = [['securite', 'shield', 'Sécurité'], ['confort', 'thermometer', 'Confort'], ['lumieres', 'lightbulb', 'Lumières'], ['automatismes', 'workflow', 'Automatismes']] as const;
const RESERVE = 20;

function Dehors({ d }: { d: Synthese['dehors'] }) {
  const maintenant = useMaintenant(5000);
  return (
    <div className="dehors">
      <b className="tab">{temperature(d.temperature_c)}</b>
      <div className="petit att tab">{d.q === 'estimee' ? 'dehors, estimé' : 'dehors'} · {hhmm(maintenant)}</div>
    </div>
  );
}

/** Le prévu s'arrondit à l'entier dès 10 kWh : une prévision au dixième mentirait. */
const prevu = (x: number) => nombre(x, x >= 10 ? 0 : 1);

function Chiffres({ e }: { e: Energie }) {
  const maintenant = useMaintenant(10000), ts = usePoint('energie:bilan/maison_w')?.ts, perime = e.q === 'perimee', cl = perime ? 'perime' : '', vu = perime && ts ? age(ts, maintenant) : null;
  const repos = e.batterie_w !== null && Math.abs(e.batterie_w) < 15, soc: Paire = e.soc_pct === null ? ['—', ''] : [nombre(e.soc_pct), '%'];
  return (
    <div className="chiffres" style={{ order: 2 }}>
      <Chiffre classe={cl} nom="Soleil" couleur="--m-solaire" valeur={puissancePaire(e.soleil_w)} vers="/energie/solaire"
        sous={vu ?? (e.soleil_prevu_kwh === null ? `${kwh(e.soleil_jour_kwh)} aujourd’hui` : `${kwh(e.soleil_jour_kwh)} sur ${prevu(e.soleil_prevu_kwh)} prévus`)}
        jauge={e.soleil_prevu_kwh !== null && e.soleil_jour_kwh !== null && <Jauge libelle="Soleil reçu sur le soleil prévu, en kWh" valeur={e.soleil_jour_kwh} max={e.soleil_prevu_kwh} />} />
      <Chiffre classe={cl} nom="Maison" couleur="--m-maison" valeur={puissancePaire(e.maison_w)} sous={vu ?? (e.maison_jour_kwh === null ? '' : `${kwh(e.maison_jour_kwh)} aujourd’hui`)} vers="/energie/usages" />
      <Chiffre classe={cl} nom="Batterie" couleur="--m-batterie" valeur={soc} sous={vu ?? (repos ? 'au repos' : puissanceSignee(e.batterie_w))} vers="/energie/batteries"
        jauge={e.soc_pct !== null && <Jauge libelle="Charge de la batterie" valeur={e.soc_pct} repere={RESERVE} />} />
      <Chiffre classe="dispo" nom="Énergie disponible" valeur={[e.niveau ? NIVEAUX[e.niveau] : '—', '']} sous={e.niveau_detail} vers="/energie" />
    </div>
  );
}

/** Liste choisie par la maison, la même sur tous les écrans. */
function useFavoris(): string[] {
  const [l, setL] = useState<string[]>([]);
  useEffect(() => {
    const c = new AbortController();
    fetch('/api/v1/maison/preferences', { signal: c.signal }).then((r) => r.json()).then((p) => setL((p.favoris?.valeur ?? []).slice(0, 8))).catch(() => { /* la carte reste absente */ });
    return () => c.abort();
  }, []);
  return l;
}

export default function Accueil() {
  const s = useSujet('synthese'), ruban = useSujet('ruban'), registre = useSujet('registre'), favoris = useFavoris();
  const [periode, setPeriode] = useChoix('maison.ruban', PERIODES), [vue, setVue] = useChoix('maison.coupe', VUES);
  if (!s) {
    return <><Entete titre="Maison" phrase={<Attente />} /><div className="grille accueil"><div className="g-8 pile"><Silhouette hauteur={124} /><Silhouette hauteur={330} /></div><div className="g-4 pile"><Silhouette hauteur={240} /></div></div></>;
  }
  const critique = s.ton === 'critique';
  return (
    <>
      <Entete titre={critique ? <span className="ligne critique"><Icone nom="octagon-alert" />{s.titre}</span> : s.titre} phrase={s.phrase} droite={<Dehors d={s.dehors} />} />
      <div className="grille accueil">
        <div className="g-8 pile">
          <Chiffres e={s.energie} />
          <Carte classe="ruban" titre="Le ruban du jour" ordre={5} plus={<Segments classe="pousse" libelle="Période du ruban" valeurs={PERIODES} actif={periode} surChoix={setPeriode} />}>
            {ruban ? <Ruban r={ruban} energie={s.energie} periode={periode} /> : <Silhouette hauteur={262} />}
            <div className="legende">
              {[['Soleil', '--m-solaire'], ['Maison', '--m-maison'], ['Batterie', '--m-batterie']].map(([n, c]) => <span key={n}><i style={{ '--c': `var(${c})` } as CSSProperties} />{n}</span>)}
              {ruban && ruban.futur.ts.length > 0
                ? <><span><i className="pt" style={{ '--c': 'var(--s-texte-attenue)' } as CSSProperties} />Prévu</span><span><i className="carre" style={{ '--c': 'color-mix(in srgb, var(--m-solaire) 24%, transparent)' } as CSSProperties} />Fourchette probable</span></>
                : ruban && <span>Prévision indisponible</span>}
            </div>
          </Carte>
          <Carte titre="La maison" ordre={7} plus={<Segments classe="pousse" libelle="Ce que montre la coupe" valeurs={VUES} actif={vue} surChoix={setVue} />}>
            {registre ? <Coupe registre={registre} pieces={s.pieces} vue={vue} /> : <Silhouette hauteur={400} />}
          </Carte>
        </div>
        <div className="g-4 pile">
          <ATraiter liste={s.a_traiter} ordre={1} />
          {registre && favoris.length > 0 && <Carte titre="Favoris" plate ordre={3}><div className="tuiles deux">{favoris.map((o) => <Tuile key={o} objet={o} />)}</div></Carte>}
          {s.conseil && <ConseilCarte key={s.conseil.genre} c={s.conseil} ordre={4} />}
          <Carte ordre={6}>
            <div className="liste">{RESUMES.map(([cle, icone, nom]) => <Rang key={cle} icone={icone} titre={nom} texte={s.resumes[cle]} vers={`/${cle}`} />)}</div>
          </Carte>
        </div>
      </div>
    </>
  );
}
