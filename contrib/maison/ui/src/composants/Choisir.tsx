/** Un choix parmi quelques valeurs, envoyé d'un appui ; `actif` inconnu : aucun n'est marqué. */
export function Choisir({ nom, valeurs, actif, desactive, surChoix }: { nom: string; valeurs: readonly (readonly [valeur: string, texte: string])[]; actif: string | null; desactive?: boolean; surChoix: (v: string) => void }) {
  return (
    <div className="segments choix" role="group" aria-label={nom}>
      {valeurs.map(([v, t]) => <button key={v} type="button" disabled={desactive} aria-pressed={v === actif} onClick={() => surChoix(v)}>{t}</button>)}
    </div>
  );
}
