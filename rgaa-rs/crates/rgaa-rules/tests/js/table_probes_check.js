// Sondes de tableaux (5.x) et de groupes de champs (11.6) de `plan_snippets.rs` contre des fragments HTML (jsdom, sans navigateur).
// Contrat : l'issue attendue ; `undefined` = succès, qui doit alors porter `pass: true`.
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
  if (outcome === undefined) assert.equal(r.pass, true, `${label}: ${JSON.stringify(r)}`);
  checked += 1;
  return r;
}

// 5.1 : plusieurs lignes d'en-tête sans résumé -> fail ; spans/headers seuls -> review ;
// résumé présent -> review (sa pertinence est humaine) ; aucun tableau complexe -> pass.
const twoHeadRows = '<thead><tr><th>A</th></tr><tr><th>B</th></tr></thead>';
expect('5.1 fixture fail', '5.1', fixture('5.1-complex-table-summary-fail'), 'fail');
expect('5.1 fixture pass', '5.1', fixture('5.1-complex-table-summary-pass'), 'review');
expect('5.1 spans seuls', '5.1', '<table><tr><td colspan="2">T</td></tr></table>', 'review');
expect('5.1 headers seul', '5.1', '<table><tr><th id="a">A</th></tr><tr><td headers="a">1</td></tr></table>', 'review');
expect('5.1 attribut summary', '5.1', `<table summary="Ventes par région et par an">${twoHeadRows}</table>`, 'review');
expect('5.1 caption vide', '5.1', `<table><caption> </caption>${twoHeadRows}</table>`, 'fail');
expect('5.1 paragraphe précédent', '5.1', `<p>Ventes par région, ventilées par année.</p><table>${twoHeadRows}</table>`, 'review');
expect('5.1 caption du tableau imbriqué', '5.1', `<table>${twoHeadRows}<tr><td><table><caption>Détail</caption><tr><td>1</td></tr></table></td></tr></table>`, 'fail');
expect('5.1 aria-describedby cassé', '5.1', `<table aria-describedby="absent">${twoHeadRows}</table>`, 'fail');
expect('5.1 tableau simple', '5.1', '<table><tr><th>A</th></tr><tr><td>1</td></tr></table>', undefined);

// 5.4 : chaque cas défaillant seul -> fail ; tout autre titre valide -> succès.
expect('5.4 fixture fail', '5.4', fixture('5.4-table-title-association-fail'), 'fail');
expect('5.4 fixture pass', '5.4', fixture('5.4-table-title-association-pass'), undefined);
expect('5.4 caption vide seule', '5.4', '<table><caption> </caption><tr><td>1</td></tr></table>', 'fail');
expect('5.4 labelledby cassé seul', '5.4', '<table aria-labelledby="absent"><tr><td>1</td></tr></table>', 'fail');
expect('5.4 labelledby résolu', '5.4', '<h2 id="t">Ventes</h2><table aria-labelledby="t"><tr><td>1</td></tr></table>', undefined);
expect('5.4 caption image', '5.4', '<table><caption><img alt="Ventes 2024" src="t.png"></caption><tr><td>1</td></tr></table>', undefined);
expect('5.4 labelledby cassé + aria-label', '5.4', '<table aria-labelledby="absent" aria-label="Ventes"><tr><td>1</td></tr></table>', undefined);
expect('5.4 caption vide + title', '5.4', '<table title="Ventes 2024"><caption> </caption><tr><td>1</td></tr></table>', undefined);
expect('5.4 labelledby vers une image', '5.4', '<img id="n" alt="Ventes 2024" src="v.png"><table aria-labelledby="n"><tr><td>1</td></tr></table>', undefined);
expect('5.4 sans titre : silence', '5.4', '<table><tr><td>1</td></tr></table>', undefined);

// 5.5 : jamais fail (la pertinence est humaine) ; tout tableau titré -> review.
expect('5.5 fixture fail', '5.5', fixture('5.5-table-title-clarity-fail'), 'review');
expect('5.5 fixture pass', '5.5', fixture('5.5-table-title-clarity-pass'), 'review');
const cap = (c) => `<table><caption>${c}</caption><tr><td>1</td></tr></table>`;
assert.equal(expect('5.5 générique seul', '5.5', cap('Tableau') + cap('Ventes 2024'), 'review').nodes, 1);
assert.equal(expect('5.5 dupliqué seul', '5.5', cap('Ventes 2024') + cap('Ventes 2024'), 'review').nodes, 2);
assert.equal(expect('5.5 générique et dupliqué', '5.5', cap('Tableau') + cap('Tableau'), 'review').nodes, 2);
assert.equal(expect('5.5 titres clairs', '5.5', cap('Ventes 2024') + cap('Effectifs 2024'), 'review').nodes, 0);
expect('5.5 sans titre : silence', '5.5', '<table><tr><td>1</td></tr></table>', undefined);

// 11.6 (même harnais jsdom, contrat legacy `pass`) : un nom ARIA vide ou non résolu ne
// nomme pas le groupe ; un role=group sans champ n'est pas un regroupement de champs.
for (const [label, html, pass] of [
  ['aria-label vide', '<div role="radiogroup" aria-label=" "><input type="radio"></div>', false],
  ['labelledby cassé', '<fieldset aria-labelledby="absent"><input></fieldset>', false],
  ['labelledby résolu', '<p id="g">Adresse</p><fieldset aria-labelledby="g"><input></fieldset>', true],
  ['legend image', '<fieldset><legend><img alt="Adresse" src="a.png"></legend><input></fieldset>', true],
  ['group de combobox', '<div role="group"><div role="combobox"></div></div>', false],
  ['labelledby vers une image', '<img id="g" alt="Adresse" src="a.png"><fieldset aria-labelledby="g"><input></fieldset>', true],
  ['préfixe commun des labels', '<div role="group"><label>Adresse de livraison : rue <input></label><label>Adresse de livraison : ville <input></label></div>', true],
  ['labels sans préfixe commun', '<div role="group"><label>Oui <input type="radio"></label><label>Non <input type="radio"></label></div>', false],
  ['group sans champ', '<div role="group"><button>A</button></div>', true],
]) {
  const r = probe('11.6', html);
  assert.equal(r.pass, pass, `11.6 ${label}: ${JSON.stringify(r)}`);
  checked += 1;
}

console.log(`table probes: ${checked} checks ok`);
