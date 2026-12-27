// Tire de src/types.ts la forme de chaque document (contrat.json), que le test Rust « contrat » compare aux
// documents construits : un champ ajouté d'un seul côté fait échouer la construction.
import { readFileSync, writeFileSync } from 'node:fs';
import ts from 'typescript';

const f = ts.createSourceFile('types.ts', readFileSync(new URL('../src/types.ts', import.meta.url), 'utf8'), ts.ScriptTarget.ES2022, true);
const K = ts.SyntaxKind, simples = { [K.NumberKeyword]: 'nombre', [K.StringKeyword]: 'texte', [K.BooleanKeyword]: 'booleen', [K.NullKeyword]: 'null', [K.UnknownKeyword]: 'tout' };
function forme(t) {
  if (simples[t.kind]) return simples[t.kind];
  if (ts.isParenthesizedTypeNode(t)) return forme(t.type);
  if (ts.isArrayTypeNode(t)) return { liste: forme(t.elementType) };
  if (ts.isUnionTypeNode(t)) return { un: t.types.map(forme) };
  if (ts.isLiteralTypeNode(t)) return t.literal.kind === K.NullKeyword ? 'null' : { mot: ts.isNumericLiteral(t.literal) ? Number(t.literal.text) : t.literal.text };
  if (ts.isTypeLiteralNode(t)) return { champs: champs(t.members) };
  if (ts.isTupleTypeNode(t)) return 'tout';
  if (ts.isTypeReferenceNode(t)) { const n = t.typeName.text; return n === 'Record' ? { table: forme(t.typeArguments[1]) } : { type: n }; }
  if (ts.isIndexedAccessTypeNode(t) || ts.isTypeOperatorNode(t)) return 'tout';
  throw new Error(`forme inconnue : ${t.getText()}`);
}
const champs = m => Object.fromEntries(m.map(p => [p.name.text, p.questionToken ? { un: [forme(p.type), 'absent'] } : forme(p.type)]));
const contrat = {};
for (const d of f.statements) {
  if (ts.isInterfaceDeclaration(d)) {
    // Les champs hérités viennent d'abord : l'interface mère est déclarée plus haut.
    const meres = (d.heritageClauses ?? []).flatMap(h => h.types.map(x => contrat[x.expression.text].champs));
    contrat[d.name.text] = { champs: Object.assign({}, ...meres, champs(d.members)) };
  }
  else if (ts.isTypeAliasDeclaration(d)) contrat[d.name.text] = forme(d.type);
}
writeFileSync(new URL('../contrat.json', import.meta.url), `{\n${Object.entries(contrat).map(([n, c]) => ` "${n}": ${JSON.stringify(c)}`).join(',\n')}\n}\n`);
console.log(`contrat.json : ${Object.keys(contrat).length} formes`);
