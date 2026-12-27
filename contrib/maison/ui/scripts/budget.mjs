// L'écran d'accueil pèse 120 Ko compressés au plus (JS et CSS, hors police) : docs/dashboards/01-architecture.md § 13.
import { readdirSync, readFileSync } from 'node:fs';
import { gzipSync } from 'node:zlib';

const LIMITE = 120 * 1024, d = new URL('../dist/', import.meta.url), html = readFileSync(new URL('index.html', d), 'utf8');
if (/<script(?![^>]*\bsrc=)/.test(html)) throw new Error('index.html : script en ligne, refusé par la politique de sécurité');
const premiers = [...html.matchAll(/(?:src|href)="\/(assets\/[^"]+)"/g)].map(m => m[1]), poids = n => gzipSync(readFileSync(new URL(n, d))).length;
// L'Accueil se charge à part : son fichier, puis tout ce qu'il importe.
const tous = readdirSync(new URL('assets/', d)), suite = premiers.concat(tous.filter(n => /^Accueil-.*\.js$/.test(n)).map(n => `assets/${n}`));
if (suite.length === premiers.length) throw new Error('écran Accueil introuvable dans dist/assets');
for (const n of suite) if (n.endsWith('.js')) for (const m of readFileSync(new URL(n, d), 'utf8').matchAll(/(?:from|import)\s*"\.\/([^"]+)"/g)) if (!suite.includes(`assets/${m[1]}`)) suite.push(`assets/${m[1]}`);
const total = suite.reduce((s, n) => s + poids(n), 0), ko = n => `${(n / 1024).toFixed(1)} Ko`;
for (const n of readdirSync(new URL('assets/', d))) console.log(`${suite.includes(`assets/${n}`) ? '•' : ' '} ${n}  ${ko(poids(`assets/${n}`))}`);
console.log(`Accueil : ${ko(total)} sur ${ko(LIMITE)}`);
if (total > LIMITE) process.exit(1);
