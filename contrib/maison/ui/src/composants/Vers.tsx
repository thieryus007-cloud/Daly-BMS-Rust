import type { CSSProperties, ReactNode } from 'react';
import { Lien, livre } from '../routes';

/** Lien vers un écran s'il est livré, simple bloc sinon : rien ne mène à une page absente. */
export function Vers({ vers, children, ...reste }: { vers?: string; className?: string; style?: CSSProperties; title?: string; children: ReactNode }) {
  return vers && livre(vers) ? <Lien vers={vers} {...reste}>{children}</Lien> : <div {...reste}>{children}</div>;
}
