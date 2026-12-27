// L'écran d'accueil pèse 120 Ko compressés au plus (JS et CSS, hors police) : docs/dashboards/01-architecture.md § 13.
import { readdirSync, readFileSync } from 'node:fs';
import { gzipSync } from 'node:zlib';

const LIMITE = 120 * 1024, d = new URL('../dist/', import.meta.url), html = readFileSync(new URL('index.html', d), 'utf8');
if (/<script(?![^>]*\bsrc=)/.test(html)) throw new Error('index.html : script en ligne, refusé par la politique de sécurité');
const premiers = [...html.matchAll(/(?:src|href)="\/(assets\/[^"]+)"/g)].map(m => m[1]), poids = n => gzipSync(readFileSync(new URL(n, d))).length;
const total = premiers.reduce((s, n) => s + poids(n), 0), ko = n => `${(n / 1024).toFixed(1)} Ko`;
for (const n of readdirSync(new URL('assets/', d))) console.log(`${premiers.includes(`assets/${n}`) ? '•' : ' '} ${n}  ${ko(poids(`assets/${n}`))}`);
console.log(`Accueil : ${ko(total)} sur ${ko(LIMITE)}`);
if (total > LIMITE) process.exit(1);
