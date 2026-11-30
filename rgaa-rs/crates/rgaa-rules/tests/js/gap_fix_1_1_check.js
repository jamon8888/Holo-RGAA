// Sonde gapfix-1-1 contre les fixtures `1.1-t{4,7,8}-*` de rgaa-test-corpus, sous jsdom.
// Garde : jamais `pass` (couverture partielle) ; `fail` + preuve sur 1.1.7/1.1.8 ; `review` sur 1.1.4.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vm = require('node:vm');
const { JSDOM } = require('jsdom');

const rust = fs.readFileSync(path.join(__dirname, '../../src/gap_fix.rs'), 'utf8');
const start = rust.indexOf('m.insert("1.1".into(), r#"') + 'm.insert("1.1".into(), r#"'.length;
const snippet = rust.slice(start, rust.indexOf('"#', start));
const dir = path.join(__dirname, '../../../rgaa-test-corpus/criteria');

const run = (name) => {
  const { window } = new JSDOM(fs.readFileSync(path.join(dir, `${name}.html`), 'utf8'));
  return JSON.parse(vm.runInContext(snippet, vm.createContext({ document: window.document })));
};

// [fixture, outcome attendu, fragment de preuve attendu (ou null)]
const cases = [
  ['1.1-t7-embed-fail', 'fail', 'embed#logo'],
  ['1.1-t7-embed-pass', 'review', null],
  ['1.1-t8-canvas-fail', 'fail', 'canvas#graphique'],
  ['1.1-t8-canvas-pass', 'review', null],
  ['1.1-t4-server-map-review', 'review', 'img:nth-of-type(1)'],
  ['1.1-t4-server-map-pass', 'review', null],
];
for (const [name, outcome, proof] of cases) {
  const r = run(name);
  assert.equal(r.outcome, outcome, `${name}: ${JSON.stringify(r)}`);
  assert.equal(r.pass, false, `${name}: la sonde 1.1 ne rend jamais pass`);
  if (proof) {
    assert.ok(r.details.includes(`preuves : `) && r.details.includes(proof) && r.details.includes('<'), `${name}: preuve absente : ${r.details}`);
  } else {
    assert.equal(r.nodes, 0, `${name}: faux positif : ${r.details}`);
  }
}
console.log(`gap_fix 1.1: ${cases.length} checks ok`);
