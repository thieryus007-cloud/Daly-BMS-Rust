/** Montre l'état voulu pendant la demande, l'état relu sinon ; envoie toujours un état explicite. */
export function Interrupteur({ marche, libelle, desactive, surChoix }: { marche: boolean; libelle: string; desactive?: boolean; surChoix: (marche: boolean) => void }) {
  return <button type="button" className="inter" role="switch" aria-checked={marche} aria-label={libelle} disabled={desactive} onClick={() => surChoix(!marche)} />;
}
