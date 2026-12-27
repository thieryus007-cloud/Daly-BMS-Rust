import { useEffect, useState } from 'react';

/** Forme grise avant le premier instantané, sans animation. */
export function Silhouette({ hauteur, nombre = 1 }: { hauteur: number; nombre?: number }) {
  return <>{Array.from({ length: nombre }, (_, i) => <div key={i} className="silhouette" style={{ height: hauteur }} aria-hidden="true" />)}</>;
}

/** Après 4 s sans réponse, le dit. */
export function Attente() {
  const [long, setLong] = useState(false);
  useEffect(() => { const t = setTimeout(() => setLong(true), 4000); return () => clearTimeout(t); }, []);
  return <p className="petit att" role="status">{long ? 'Le service met du temps à répondre.' : ''}</p>;
}
