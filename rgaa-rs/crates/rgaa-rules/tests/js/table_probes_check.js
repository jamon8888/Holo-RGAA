// Sondes de tableaux (5.x) de `plan_snippets.rs` contre des fragments HTML (jsdom, sans navigateur).
// Contrat par test : fixture conforme -> ni fail ni review ; non conforme -> l'issue attendue.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const { JSDOM } = require('jsdom');

const src = fs.readFileSync(path.join(__dirname, '../../src/plan_snippets.rs'), 'utf8');
const snippets = {};
for (const m of src.matchAll(/"(\d+\.\d+)",\s*r#"([\s\S]*?)"#,?\s*\),/g)) snippets[m[1]] = m[2];
const corpus = path.join(__dirname, '../../../rgaa-test-corpus/criteria');

let checked = 0;
function probe(id, html) {
  assert.ok(snippets[id], `aucun snippet pour ${id}`);
  const w = new JSDOM(html, { runScripts: 'outside-only' }).window;
  return JSON.parse(w.eval(snippets[id]));
}
const fixture = (name) => fs.readFileSync(path.join(corpus, `${name}.html`), 'utf8');
function expect(label, id, html, outcome) {
  const r = probe(id, html);
  assert.equal(r.outcome, outcome, `${label}: ${JSON.stringify(r)}`);
  checked += 1;
}

// 5.1 : « clairement complexe » (headers, plusieurs lignes d'en-tête) -> fail ; spans seuls -> review.
expect('5.1 fixture fail', '5.1', fixture('5.1-complex-table-summary-fail'), 'fail');
expect('5.1 fixture pass', '5.1', fixture('5.1-complex-table-summary-pass'), undefined);
expect('5.1 spans seuls', '5.1', '<table><tr><td colspan="2">T</td></tr></table>', 'review');
expect('5.1 headers sans résumé', '5.1', '<table><tr><th id="a">A</th></tr><tr><td headers="a">1</td></tr></table>', 'fail');
expect('5.1 tableau simple', '5.1', '<table><tr><th>A</th></tr><tr><td>1</td></tr></table>', undefined);

// 5.4 : titre vide ou aria-labelledby sans texte -> fail ; titre renseigné -> rien.
expect('5.4 fixture fail', '5.4', fixture('5.4-table-title-association-fail'), 'fail');
expect('5.4 fixture pass', '5.4', fixture('5.4-table-title-association-pass'), undefined);
expect('5.4 labelledby résolu', '5.4', '<h2 id="t">Ventes</h2><table aria-labelledby="t"><tr><td>1</td></tr></table>', undefined);
expect('5.4 sans titre : silence', '5.4', '<table><tr><td>1</td></tr></table>', undefined);

// 5.5 : titre générique ou dupliqué -> review (jamais fail : la pertinence est humaine).
expect('5.5 fixture fail', '5.5', fixture('5.5-table-title-clarity-fail'), 'review');
expect('5.5 fixture pass', '5.5', fixture('5.5-table-title-clarity-pass'), undefined);
expect('5.5 sans titre : silence', '5.5', '<table><tr><td>1</td></tr></table>', undefined);

console.log(`table probes: ${checked} checks ok`);
