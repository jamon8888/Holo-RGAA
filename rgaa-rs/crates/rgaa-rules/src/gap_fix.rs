use rgaa_core::{Classification, CriterionResult, CriterionStatus, MechanismRegistry, Violation};
use std::collections::HashMap;
use std::sync::OnceLock;

/// Gap-fix rules targeting the 10 real false negatives from comparison data.
/// Each rule is a JS snippet executed via Playwright.
pub struct GapFixRules;

impl GapFixRules {
    /// Returns JS snippets for each gap-fix criterion.
    /// Each snippet returns JSON: { "pass": bool, "details": string, "nodes": number }
    ///
    /// Built once per process and shared read-only — no longer rebuilt on every call.
    #[must_use]
    pub fn snippets() -> &'static HashMap<String, &'static str> {
        static SNIPPETS: OnceLock<HashMap<String, &'static str>> = OnceLock::new();
        SNIPPETS.get_or_init(Self::build_snippets)
    }

    fn build_snippets() -> HashMap<String, &'static str> {
        let mut m: HashMap<String, &str> = HashMap::new();

        // 1.1 : quatre porteurs qu'aucune règle axe ne décide, plus le rattrapage de
        // <picture> qu'axe manque (#366).
        //
        //   1.1.1 <img> sans attribut alt, y compris sous <picture> — manquement certain.
        //   1.1.7 <embed type="image/…"> et 1.1.8 <canvas> : « possède une alternative
        //         textuelle ET un attribut role="img" ». Quand l'auteur a posé role="img",
        //         il a déclaré l'élément porteur d'information : l'alternative manquante est
        //         alors un manquement décidable.
        //   1.1.4 image réactive côté serveur (<img ismap> dans un lien) : l'applicabilité
        //         est certaine, le mécanisme de remplacement ne se lit pas dans le DOM.
        //
        // Hors de ces cas, la sonde ne tranche pas : qu'un <canvas> ou un <embed> soit
        // porteur d'information est un jugement éditorial. Un élément ni masqué ni pourvu
        // d'alternative est signalé en revue, avec les deux branches énoncées — 1.1 s'il est
        // informatif, 1.2 s'il est décoratif. Lui attribuer un `fail` sur 1.1 serait une
        // non-conformité inventée dans la seconde branche. La sonde ne rend jamais `pass`.
        m.insert("1.1".into(), r#"
            (() => {
                const text = (el, attr) => (el.getAttribute(attr) || '').trim();
                const named = (el) => ['aria-label', 'aria-labelledby', 'title']
                    .some((attr) => text(el, attr) !== '');
                const imageType = (el) => (el.getAttribute('type') || '')
                    .toLowerCase().startsWith('image/');
                const hidden = (el) => el.getAttribute('aria-hidden') === 'true';
                const innerAlternative = (el) => (el.textContent || '').trim() !== '';
                const adjacentFallback = (el) => {
                    const next = el.nextElementSibling;
                    return !!next && (next.matches('a[href], button')
                        || !!next.querySelector('a[href], button'));
                };

                const fails = [];
                const reviews = [];
                // Preuve : sélecteur + extrait HTML, portés par `details` (seul champ relayé).
                const proofs = [];
                const prove = (test, el) => {
                    const tag = el.tagName.toLowerCase();
                    const same = Array.from((el.parentElement || { children: [el] }).children)
                        .filter((n) => n.tagName === el.tagName);
                    const selector = el.id ? `${tag}#${el.id}`
                        : `${tag}:nth-of-type(${same.indexOf(el) + 1})`;
                    proofs.push(`${test} ${selector} ${(el.outerHTML || '').slice(0, 120)}`);
                };

                // 1.1.1 — aucune alternative possible sans attribut alt.
                const noAlt = new Set([
                    ...document.querySelectorAll('img:not([alt])'),
                    ...document.querySelectorAll('picture img:not([alt])'),
                ]);
                noAlt.forEach((el) => prove('1.1.1', el));
                if (noAlt.size > 0) { fails.push(`1.1.1 (<img> sans alt) x${noAlt.size}`); }

                // 1.1.7 / 1.1.8 — <embed type="image/…"> et <canvas>.
                const carriers = [
                    ['1.1.7', 'embed', 'embed[type]', imageType],
                    ['1.1.8', 'canvas', 'canvas', () => true],
                ];
                for (const [test, label, selector, applies] of carriers) {
                    const found = Array.from(document.querySelectorAll(selector)).filter(applies);
                    const declaredImage = found.filter(
                        (el) => el.getAttribute('role') === 'img'
                    );
                    const bad = declaredImage.filter(
                        (el) => !named(el) && !innerAlternative(el) && !adjacentFallback(el)
                    );
                    if (bad.length > 0) {
                        bad.forEach((el) => prove(test, el));
                        fails.push(`${test} (<${label}> role="img" sans alternative) x${bad.length}`);
                    }
                    const unsettled = found.filter((el) =>
                        el.getAttribute('role') !== 'img' && !hidden(el)
                        && !named(el) && !innerAlternative(el) && !adjacentFallback(el)
                    );
                    if (unsettled.length > 0) {
                        unsettled.forEach((el) => prove(test, el));
                        reviews.push(`${test} (<${label}> ni masque ni pourvu d'alternative : `
                            + `${test} s'il est informatif, 1.2 s'il est decoratif) `
                            + `x${unsettled.length}`);
                    }
                }

                // 1.1.4 — image réactive côté serveur.
                const serverMaps = Array.from(document.querySelectorAll('img[ismap]'))
                    .filter((img) => !!img.closest('a[href]'));
                if (serverMaps.length > 0) {
                    serverMaps.forEach((el) => prove('1.1.4', el));
                    reviews.push(`1.1.4 (image reactive cote serveur : le mecanisme equivalent `
                        + `ne se lit pas dans le DOM) x${serverMaps.length}`);
                }

                // Dix preuves suffisent à localiser le motif ; au-delà, `details` enfle sans rien apprendre.
                const shown = proofs.slice(0, 10).join(' ; ')
                    + (proofs.length > 10 ? ` ; (+${proofs.length - 10} autres)` : '');
                const evidence = proofs.length > 0 ? ` | preuves : ${shown}` : '';
                const count = (entries) => entries.reduce(
                    (sum, entry) => sum + parseInt(entry.slice(entry.lastIndexOf('x') + 1), 10), 0
                );

                if (fails.length > 0) {
                    return JSON.stringify({
                        outcome: 'fail',
                        pass: false,
                        nodes: count(fails),
                        details: `${count(fails)} element(s) porteur(s) d'information sans `
                            + `alternative textuelle : ${fails.join(', ')}${evidence}`
                    });
                }
                if (reviews.length > 0) {
                    return JSON.stringify({
                        outcome: 'review',
                        pass: false,
                        nodes: count(reviews),
                        details: `${count(reviews)} element(s) a examiner : ${reviews.join(', ')}${evidence}`,
                        reason: `le caractere informatif d'un <canvas>, d'un <embed> ou d'une `
                            + `image reactive cote serveur ne se lit pas dans le balisage`
                    });
                }
                return JSON.stringify({
                    outcome: 'review',
                    pass: false,
                    nodes: 0,
                    details: `aucun manquement decidable sur les porteurs examines`,
                    reason: `la sonde ne couvre que 1.1.1, 1.1.4, 1.1.7 et 1.1.8 ; les autres `
                        + `tests de 1.1 relevent d'axe-core`
                });
            })()
        "#);

        // 1.2 : « Chaque image DE DÉCORATION est-elle correctement ignorée ? ». Les six
        // tests ne s'appliquent qu'aux images décoratives, et rien dans le balisage ne dit
        // qu'une image l'est : c'est un jugement éditorial. La sonde ne tranche donc que la
        // contradiction décidable — un élément déclaré décoratif qui porte malgré tout une
        // alternative, ce que chaque test interdit mot pour mot — et rend `review` ailleurs.
        // Elle ne rend jamais `pass` (#366).
        //
        // Les six porteurs sont examinés, avec la déclaration que chaque test exige :
        //   1.2.1 <img>                       alt="" | aria-hidden="true" | role=presentation
        //   1.2.2 <area> sans href            idem
        //   1.2.3 <object type="image/…">     aria-hidden="true" seul
        //   1.2.4 <svg>                       aria-hidden="true" seul
        //   1.2.5 <canvas>                    aria-hidden="true" seul
        //   1.2.6 <embed type="image/…">      aria-hidden="true" seul
        // Pour <object> et <canvas>, « aucun texte faisant office d'alternative » entre les
        // balises ; pour <svg>, <title>/<desc> absents ou vides et aucun attribut `title`,
        // sur la balise comme sur ses enfants.
        m.insert(
            "1.2".into(),
            r#"
            (() => {
                const text = (el, attr) => (el.getAttribute(attr) || '').trim();
                // Un aria-labelledby ne vaut alternative que si ses IDREF resolvent
                // vers du texte : un renvoi dans le vide n'expose aucun nom
                // accessible, donc ne contredit pas un alt="" et ne doit pas
                // fabriquer un `fail`.
                const labelledbyText = (el) => {
                    const ids = text(el, 'aria-labelledby');
                    if (ids === '') { return false; }
                    return ids.split(/\s+/).some((id) => {
                        const target = document.getElementById(id);
                        return !!target && (target.textContent || '').trim() !== '';
                    });
                };
                const labelled = (el) => ['title', 'aria-label']
                    .some((attr) => text(el, attr) !== '') || labelledbyText(el);
                const imageType = (el) => (el.getAttribute('type') || '')
                    .toLowerCase().startsWith('image/');
                const altHidden = (el) =>
                    (el.hasAttribute('alt') && text(el, 'alt') === '')
                    || el.getAttribute('aria-hidden') === 'true'
                    || el.getAttribute('role') === 'presentation'
                    || el.getAttribute('role') === 'none';
                const ariaHidden = (el) => el.getAttribute('aria-hidden') === 'true';
                const innerText = (el) => (el.textContent || '').trim() !== '';
                const svgLabelled = (el) => labelled(el)
                    || Array.from(el.querySelectorAll('title, desc'))
                        .some((child) => (child.textContent || '').trim() !== '')
                    || Array.from(el.querySelectorAll('*')).some((child) => labelled(child));

                const carriers = [
                    ['1.2.1', 'img', (el) => true, altHidden,
                        (el) => labelled(el) || text(el, 'alt') !== ''],
                    ['1.2.2', 'area', (el) => !el.hasAttribute('href'), altHidden,
                        (el) => labelled(el) || text(el, 'alt') !== ''],
                    ['1.2.3', 'object', imageType, ariaHidden,
                        (el) => labelled(el) || innerText(el)],
                    ['1.2.4', 'svg', (el) => true, ariaHidden, svgLabelled],
                    ['1.2.5', 'canvas', (el) => true, ariaHidden,
                        (el) => labelled(el) || innerText(el)],
                    ['1.2.6', 'embed', imageType, ariaHidden, labelled],
                ];

                let examined = 0;
                const hits = [];
                for (const [test, selector, applies, declared, competing] of carriers) {
                    const found = Array.from(document.querySelectorAll(selector)).filter(applies);
                    examined += found.length;
                    const bad = found.filter((el) => declared(el) && competing(el));
                    if (bad.length > 0) { hits.push(`${test} (<${selector}>) x${bad.length}`); }
                }
                const total = hits.reduce(
                    (sum, hit) => sum + parseInt(hit.slice(hit.lastIndexOf('x') + 1), 10), 0
                );

                if (total > 0) {
                    return JSON.stringify({
                        outcome: 'fail',
                        pass: false,
                        nodes: total,
                        details: `${total} element(s) declare(s) decoratif(s) portent malgre `
                            + `tout une alternative textuelle : ${hits.join(', ')}`
                    });
                }
                return JSON.stringify({
                    outcome: 'review',
                    pass: false,
                    nodes: examined,
                    details: `${examined} porteur(s) d'image examine(s) sur les six du `
                        + `critere, aucune contradiction de balisage`,
                    reason: `le caractere decoratif d'une image ne se lit pas dans le balisage`
                });
            })()
        "#,
        );

        // 2.1: iframe without title
        m.insert("2.1".into(), r#"
            (() => {
                const iframes = document.querySelectorAll('iframe');
                let bad = 0;
                iframes.forEach(f => { if (!f.title) bad++; });
                return JSON.stringify({ pass: bad === 0, details: `${bad} iframes without title`, nodes: bad });
            })()
        "#);

        // 3.2: contrast check with stricter threshold (0.3 vs axe-core's 0.3)
        // Asqatasun uses a stricter contrast ratio — we check for borderline cases
        m.insert("3.2".into(), r#"
            (() => {
                // Structural check: flag text elements with inline color styles
                // that might indicate manual color usage without sufficient contrast
                const textEls = document.querySelectorAll('p, span, h1, h2, h3, h4, h5, h6, a, li, td, th, label, button');
                let suspicious = 0;
                textEls.forEach(el => {
                    const style = window.getComputedStyle(el);
                    const color = style.color;
                    const bg = style.backgroundColor;
                    // Flag if both are inline and might be low contrast
                    if (el.style.color && el.style.backgroundColor) suspicious++;
                });
                return JSON.stringify({ pass: true, details: `${suspicious} suspicious color pairs (axe handles contrast)`, nodes: suspicious });
            })()
        "#);

        // 6.1: links without meaningful text (stricter than axe)
        m.insert("6.1".into(), r#"
            (() => {
                const links = document.querySelectorAll('a[href]');
                let bad = 0;
                links.forEach(a => {
                    const text = (a.textContent || '').trim();
                    const ariaLabel = a.getAttribute('aria-label');
                    const ariaLabelledby = a.getAttribute('aria-labelledby');
                    const img = a.querySelector('img[alt]');
                    const title = a.getAttribute('title');
                    if (!text && !ariaLabel && !ariaLabelledby && !img && !title) bad++;
                });
                return JSON.stringify({ pass: bad === 0, details: `${bad} links without text`, nodes: bad });
            })()
        "#);

        // 8.3: html lang attribute present (stricter check)
        m.insert("8.3".into(), r#"
            (() => {
                const lang = document.documentElement.getAttribute('lang');
                const valid = lang && lang.length >= 2 && /^[a-z]{2,3}(-[A-Z]{2})?(-[a-z]+)?$/.test(lang);
                return JSON.stringify({ pass: !!valid, details: lang || 'missing', nodes: valid ? 0 : 1 });
            })()
        "#);

        // 8.5: page title present and non-empty
        m.insert("8.5".into(), r#"
            (() => {
                const title = document.title;
                const valid = title && title.trim().length > 0;
                return JSON.stringify({ pass: !!valid, details: title || 'missing', nodes: valid ? 0 : 1 });
            })()
        "#);

        // 11.1: form inputs without labels (stricter than axe)
        m.insert("11.1".into(), r#"
            (() => {
                const inputs = document.querySelectorAll('input:not([type="hidden"]):not([type="submit"]):not([type="button"]):not([type="reset"]), select, textarea');
                let bad = 0;
                inputs.forEach(input => {
                    const id = input.id;
                    const hasLabel = id && document.querySelector(`label[for="${id}"]`);
                    const hasAriaLabel = input.getAttribute('aria-label');
                    const hasAriaLabelledby = input.getAttribute('aria-labelledby');
                    const wrappedInLabel = input.closest('label');
                    const hasTitle = input.getAttribute('title');
                    if (!hasLabel && !hasAriaLabel && !hasAriaLabelledby && !wrappedInLabel && !hasTitle) bad++;
                });
                return JSON.stringify({ pass: bad === 0, details: `${bad} inputs without labels`, nodes: bad });
            })()
        "#);

        // 11.4: label and input not adjacent (proximity check)
        m.insert("11.4".into(), r#"
            (() => {
                const labels = document.querySelectorAll('label[for]');
                let bad = 0;
                labels.forEach(label => {
                    const input = document.getElementById(label.getAttribute('for'));
                    if (input) {
                        const labelRect = label.getBoundingClientRect();
                        const inputRect = input.getBoundingClientRect();
                        const distance = Math.abs(labelRect.bottom - inputRect.top);
                        if (distance > 100) bad++;
                    }
                });
                return JSON.stringify({ pass: bad === 0, details: `${bad} labels too far from inputs`, nodes: bad });
            })()
        "#);

        // 12.7: skip link present (stricter pattern matching)
        m.insert("12.7".into(), r##"
            (() => {
                const links = document.querySelectorAll('a[href^="#"]');
                const skipPatterns = ['aller au contenu', 'skip to content', 'aller au menu', 'skip to main', 'contenu principal', 'main content'];
                const hasSkip = Array.from(links).some(a => {
                    const text = (a.textContent || '').toLowerCase();
                    return skipPatterns.some(p => text.includes(p));
                });
                return JSON.stringify({ pass: hasSkip, details: hasSkip ? 'skip link found' : 'no skip link', nodes: hasSkip ? 0 : 1 });
            })()
        "##);

        // 10.2: visible content remains when CSS is disabled
        m.insert("10.2".into(), r#"
            (() => {
                const styleSheets = document.styleSheets;
                let disabledCount = 0;
                for (let i = 0; i < styleSheets.length; i++) {
                    try {
                        if (!styleSheets[i].disabled) {
                            styleSheets[i].disabled = true;
                            disabledCount++;
                        }
                    } catch (e) {
                        // cross-origin stylesheets throw, ignore
                    }
                }
                const textBefore = document.body.innerText;
                // Re-enable
                for (let i = 0; i < styleSheets.length; i++) {
                    try { styleSheets[i].disabled = false; } catch (e) {}
                }
                const textAfter = document.body.innerText;
                const pass = textBefore === textAfter;
                return JSON.stringify({ pass, details: pass ? 'text content unchanged' : 'text content changed after CSS disabled', nodes: pass ? 0 : 1 });
            })()
        "#);

        // 10.11 (reflow) deliberately has no snippet. The one removed here compared
        // scrollWidth to a hardcoded 320 *at the unchanged viewport*, so on any desktop
        // viewport it reported overflow for almost every page — a false-failure machine,
        // not a reflow check. Measuring reflow needs a real
        // Emulation.setDeviceMetricsOverride to 320x256 and a re-measure, which belongs
        // to the browser bridge; until it lands, 10.11's mechanism of record is the
        // meta-viewport axe rule mapped in #201 (partial coverage, so it can fail the
        // criterion but never pass it). See
        // docs/specs/deterministic-mechanisms-axe-cannot-supply.md, mechanism 3.

        // 10.1 (#202 item 4): presentational HTML — elements and attributes that
        // carry formatting instead of structure, plus layout spacer images. 5 of the
        // criterion's 6 tests are automatable; this covers the markup ones.
        m.insert("10.1".into(), r#"
            (() => {
                const tags = document.querySelectorAll('font, center, basefont, big, strike, tt, marquee');
                const attrs = ['align','bgcolor','cellpadding','cellspacing','valign','hspace','vspace','background','bordercolor'];
                const attrHits = document.querySelectorAll(attrs.map(a => '[' + a + ']').join(',')).length;
                let spacers = 0;
                document.querySelectorAll('img').forEach(img => {
                    const w = img.getAttribute('width');
                    const h = img.getAttribute('height');
                    const empty = img.getAttribute('alt') === '' || !img.hasAttribute('alt');
                    if ((w === '1' || h === '1') && empty) spacers++;
                });
                const total = tags.length + attrHits + spacers;
                const details = total === 0
                    ? 'no presentational markup found'
                    : tags.length + ' presentational element(s), ' + attrHits + ' presentational attribute(s), ' + spacers + ' spacer image(s)';
                return JSON.stringify({ pass: total === 0, details, nodes: total });
            })()
        "#);

        // 11.5 (#202 item 5): radio/checkbox controls sharing a name form one group and
        // must be enclosed in a fieldset or an ARIA group. 2 of 4 tests automatable.
        m.insert("11.5".into(), r#"
            (() => {
                // Un groupe vit dans son formulaire : deux formulaires distincts peuvent
                // réutiliser le même name sans former un groupe commun.
                const groups = new Map();
                const owners = [];
                document.querySelectorAll('input[type=radio][name], input[type=checkbox][name]').forEach(i => {
                    const owner = i.form || null;
                    if (!owners.includes(owner)) owners.push(owner);
                    const key = owners.indexOf(owner) + '|' + i.type + '|' + i.name;
                    if (!groups.has(key)) groups.set(key, []);
                    groups.get(key).push(i);
                });
                let bad = 0;
                const names = [];
                groups.forEach((inputs, key) => {
                    // A single control is not a group, so it needs no fieldset.
                    if (inputs.length < 2) return;
                    const enclosed = inputs.every(i =>
                        i.closest('fieldset') ||
                        i.closest('[role=group]') ||
                        i.closest('[role=radiogroup]'));
                    if (!enclosed) { bad++; names.push(key.slice(key.indexOf('|') + 1)); }
                });
                const details = bad === 0
                    ? 'every multi-control field group is enclosed'
                    : bad + ' ungrouped field group(s): ' + names.join(', ');
                return JSON.stringify({ pass: bad === 0, details, nodes: bad });
            })()
        "#);

        // 1.9 (#202 item 6): a legend must be tied to the image it describes, via
        // figure/figcaption or aria-describedby. 12 of 25 tests automatable; this covers
        // the association ones.
        m.insert("1.9".into(), r#"
            (() => {
                let bad = 0;
                const problems = [];
                document.querySelectorAll('figure').forEach((fig, idx) => {
                    const cap = fig.querySelector('figcaption');
                    // No legend at all: 1.9 governs the association between a legend
                    // and its image, so a figure carrying none is out of scope, not in
                    // violation. CMS output wraps plain images in <figure> routinely.
                    if (!cap) return;
                    if (!cap.textContent.trim()) {
                        bad++;
                        problems.push('figure ' + idx + ': empty figcaption');
                        return;
                    }
                    const media = fig.querySelector('img, svg, object, canvas, video, audio');
                    // A figure need not wrap media; a captioned code sample is legitimate.
                    if (!media) return;
                    const describedBy = media.getAttribute('aria-describedby') || '';
                    const linked = cap.id !== '' && describedBy.split(/\s+/).indexOf(cap.id) !== -1;
                    const alt = (media.getAttribute('alt') || media.getAttribute('aria-label') || '').trim();
                    if (!linked && alt === '') {
                        bad++;
                        problems.push('figure ' + idx + ': caption not associated with its media');
                    }
                });
                const details = bad === 0
                    ? 'figure/figcaption associations OK'
                    : problems.join('; ');
                return JSON.stringify({ pass: bad === 0, details, nodes: bad });
            })()
        "#);

        // 10.14: CSS-only hover content accessible via keyboard
        m.insert("10.14".into(), r#"
            (() => {
                const styleSheets = document.styleSheets;
                let violations = 0;
                const hoverSelectors = new Set();
                const focusSelectors = new Set();
                
                for (let i = 0; i < styleSheets.length; i++) {
                    try {
                        const rules = styleSheets[i].cssRules || styleSheets[i].rules;
                        if (!rules) continue;
                        for (let j = 0; j < rules.length; j++) {
                            const rule = rules[j];
                            if (rule.selectorText) {
                                if (rule.selectorText.includes(':hover')) {
                                    hoverSelectors.add(rule.selectorText.replace(':hover', '').trim());
                                }
                                if (rule.selectorText.includes(':focus') || rule.selectorText.includes(':focus-within')) {
                                    focusSelectors.add(rule.selectorText.replace(':focus', '').replace(':focus-within', '').trim());
                                }
                            }
                        }
                    } catch (e) {
                        // cross-origin
                    }
                }
                
                // Check if every :hover selector has a corresponding :focus/:focus-within
                for (const hoverSel of hoverSelectors) {
                    const baseSel = hoverSel.trim();
                    let hasFocusEquivalent = false;
                    for (const focusSel of focusSelectors) {
                        if (focusSel === baseSel || focusSel.includes(baseSel) || baseSel.includes(focusSel)) {
                            hasFocusEquivalent = true;
                            break;
                        }
                    }
                    if (!hasFocusEquivalent) {
                        // Verify element exists on page
                        try {
                            const el = document.querySelector(baseSel);
                            if (el) violations++;
                        } catch (e) {}
                    }
                }
                
                return JSON.stringify({ pass: violations === 0, details: `${violations} hover-only elements without focus equivalent`, nodes: violations });
            })()
        "#);

        for (id, snippet) in crate::plan_snippets::SNIPPETS {
            let previous = m.insert((*id).into(), snippet);
            debug_assert!(previous.is_none(), "{id} already has a gap-fix snippet");
        }

        m
    }

    /// Whether a `pass: true` from this criterion's snippet is enough to assert the
    /// criterion conforms. Unknown criteria are partial: a mechanism added without
    /// declaring its coverage fails closed rather than claiming conformance.
    #[must_use]
    pub fn covers_whole_criterion(criterion_id: &str) -> bool {
        MechanismRegistry::builtin().probe_is_complete(criterion_id)
    }

    /// Parse JS execution results into `CriterionResult`s.
    ///
    /// # Contract
    ///
    /// A snippet returns `{pass, details, nodes}` (legacy) and may add two optional
    /// fields (spec §2, #262):
    ///
    /// - `outcome`: `"fail" | "pass" | "review"`. When present it takes precedence
    ///   over `pass`; when absent the outcome is derived from `pass` exactly as before.
    /// - `reason`: why a `review` was raised (`moteur absent`, `échantillon
    ///   insuffisant`…). Carried to the report through the justification and the
    ///   violation description.
    ///
    /// # Outcomes
    ///
    /// - `fail` always yields `Fail` with the evidence.
    /// - `pass` yields `Pass` **only** where the mechanism decides the whole criterion
    ///   — see [`Self::covers_whole_criterion`]. A partial mechanism finding nothing
    ///   proves nothing about the tests it does not cover, so its criterion is left
    ///   out of the results and falls to the pipeline's declared fallback (#199, #201,
    ///   #202).
    /// - `review` yields `NeedsReview`, keeping the nodes and details. It makes no
    ///   verdict, so coverage does not gate it.
    /// - An unrecognised `outcome` degrades to `review` (never to `Pass`).
    pub fn parse_results(
        js_results: &HashMap<String, serde_json::Value>,
    ) -> HashMap<String, CriterionResult> {
        let mut results = HashMap::new();

        for (criterion_id, js_result) in js_results {
            let legacy_pass = js_result
                .get("pass")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let details = js_result
                .get("details")
                .and_then(|v| v.as_str())
                .unwrap_or("");
            let reason = js_result
                .get("reason")
                .and_then(|v| v.as_str())
                .filter(|r| !r.is_empty());
            let nodes = js_result.get("nodes").and_then(|v| v.as_u64()).unwrap_or(0) as usize;

            let (outcome, unknown_outcome) = match js_result.get("outcome") {
                None | Some(serde_json::Value::Null) => (
                    if legacy_pass {
                        ProbeOutcome::Pass
                    } else {
                        ProbeOutcome::Fail
                    },
                    None,
                ),
                Some(value) => match value.as_str() {
                    Some("fail") => (ProbeOutcome::Fail, None),
                    Some("pass") => (ProbeOutcome::Pass, None),
                    Some("review") => (ProbeOutcome::Review, None),
                    _ => {
                        tracing::warn!(
                            criterion_id = %criterion_id,
                            outcome = %value,
                            "unknown gap-fix outcome; degrading to review"
                        );
                        (ProbeOutcome::Review, Some(value.to_string()))
                    }
                },
            };

            let (status, violations, justification) = match outcome {
                ProbeOutcome::Pass => {
                    if !Self::covers_whole_criterion(criterion_id) {
                        continue;
                    }
                    (CriterionStatus::Pass, vec![], None)
                }
                ProbeOutcome::Fail => (
                    CriterionStatus::Fail,
                    vec![Violation {
                        rule_id: format!("gap-fix-{criterion_id}"),
                        impact: "serious".into(),
                        description: details.to_string(),
                        nodes_affected: nodes,
                        nodes: vec![],
                        targets: vec![],
                    }],
                    Some(format!("gap-fix mechanism: {details}")),
                ),
                ProbeOutcome::Review => {
                    let reason = match (&unknown_outcome, reason) {
                        (Some(bad), _) => format!("unrecognised outcome {bad}"),
                        (None, Some(r)) => r.to_string(),
                        (None, None) => String::new(),
                    };
                    let text = match (reason.is_empty(), details.is_empty()) {
                        (false, false) => format!("{reason}: {details}"),
                        (false, true) => reason,
                        (true, _) => details.to_string(),
                    };
                    (
                        CriterionStatus::NeedsReview,
                        vec![Violation {
                            rule_id: format!("gap-fix-review-{criterion_id}"),
                            impact: "review".into(),
                            description: text.clone(),
                            nodes_affected: nodes,
                            nodes: vec![],
                            targets: vec![],
                        }],
                        Some(format!("gap-fix review: {text}")),
                    )
                }
            };

            results.insert(
                criterion_id.clone(),
                CriterionResult {
                    criterion_id: criterion_id.clone(),
                    title: String::new(),
                    classification: Classification::Deterministe,
                    status,
                    violations,
                    confidence: None,
                    raw_confidence: None,
                    justification,
                    source: "gap-fix".to_string(),
                    citations: vec![],
                    considered_sources: vec![],
                    tests: vec![],
                    automated_verdict: None,
                    verdict_basis: Vec::new(),
                    evidence: Vec::new(),
                    confidence_calibration_version: None,
                    review_required: false,
                    review_reason: None,
                    verified_status: None,
                    review_events: Vec::new(),
                },
            );
        }

        results
    }

    /// Convert Obscura's bounded Tab traversal into criterion outcomes.
    /// The trap finding is actionable evidence for 12.9; a clean bounded path
    /// remains review because a finite traversal cannot prove every state safe.
    #[must_use]
    pub fn parse_keyboard_observation(
        status: &str,
        issue_rules: &[String],
        elements_observed: usize,
    ) -> HashMap<String, CriterionResult> {
        let not_executable = status == "not_executable";
        let focus_unobserved = issue_rules.iter().any(|rule| {
            matches!(
                rule.as_str(),
                "keyboard-focus-observation-failed"
                    | "keyboard-tab-dispatch-failed"
                    | "keyboard-focus-lost"
            )
        });
        let trapped = issue_rules.iter().any(|rule| rule == "keyboard-trap");
        let no_observation = focus_unobserved && elements_observed == 0;
        let complete = status == "complete";
        let reason = if trapped {
            "Obscura detected that keyboard focus repeated on one element"
        } else if not_executable {
            "Keyboard testing is not executable under Obscura; see #29"
        } else if complete {
            "No trap was observed in the bounded Tab traversal; other page states still need review"
        } else if focus_unobserved {
            "Obscura keyboard observation was incomplete; criterion 12.9 was not fully tested"
        } else {
            "The keyboard traversal was incomplete; inspect focus order and possible traps manually"
        };
        let status_12_9 = if trapped {
            CriterionStatus::Fail
        } else if complete {
            CriterionStatus::NeedsReview
        } else {
            CriterionStatus::NotTested
        };

        [
            (
                "12.8",
                if not_executable || no_observation {
                    CriterionStatus::NotTested
                } else {
                    CriterionStatus::NeedsReview
                },
                if not_executable {
                    "Keyboard testing is not executable under Obscura; see #29".to_string()
                } else if no_observation {
                    "Obscura could not read the focused element; no keyboard observation was made"
                        .to_string()
                } else if focus_unobserved {
                    format!("Obscura observed {elements_observed} keyboard-focusable element(s) before focus observation failed; inspect the partial traversal manually")
                } else {
                    format!("Obscura observed {elements_observed} keyboard-focusable element(s); compare the actual focus sequence with visual/reading order")
                },
            ),
            ("12.9", status_12_9, reason.to_string()),
        ]
        .into_iter()
        .map(|(criterion_id, status, justification)| {
            (
                criterion_id.to_string(),
                CriterionResult {
                    criterion_id: criterion_id.to_string(),
                    title: String::new(),
                    classification: Classification::Deterministe,
                    status,
                    violations: vec![],
                    confidence: None,
                    raw_confidence: None,
                    justification: Some(justification),
                    source: "gap-fix".to_string(),
                    citations: vec![],
                    considered_sources: vec![],
                    tests: vec![],
                    automated_verdict: None,
                    verdict_basis: Vec::new(),
                    evidence: Vec::new(),
                    confidence_calibration_version: None,
                    review_required: false,
                    review_reason: None,
                    verified_status: None,
                    review_events: Vec::new(),
                },
            )
        })
        .collect()
    }
}

/// The three outcomes a probe can report (spec §2).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ProbeOutcome {
    Fail,
    Pass,
    Review,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn parse_one(criterion_id: &str, value: serde_json::Value) -> Option<CriterionResult> {
        let mut input = HashMap::new();
        input.insert(criterion_id.to_string(), value);
        GapFixRules::parse_results(&input).remove(criterion_id)
    }

    /// The three mechanisms #202 adds must actually be on the audit path: the
    /// orchestrator runs whatever `snippets()` returns, so absence here means the
    /// mechanism never executes during an audit (#202 AC1).
    #[test]
    fn the_new_mechanisms_are_on_the_audit_path() {
        let snippets = GapFixRules::snippets();
        for criterion_id in [
            "10.1", "11.5", "1.9", "1.6", "3.3", "8.7", "11.3", "11.8", "13.3", "4.12", "4.13",
            "10.9", "10.12", "10.13", "11.11", "12.8", "12.9", "12.10", "12.11", "13.10", "13.11",
            "13.12",
        ] {
            let snippet = snippets
                .get(criterion_id)
                .unwrap_or_else(|| panic!("{criterion_id} must have a gap-fix snippet"));
            assert!(
                snippet.contains("JSON.stringify"),
                "{criterion_id}'s snippet must return the {{pass, details, nodes}} contract"
            );
            assert!(
                snippet.contains("pass"),
                "{criterion_id}'s snippet must report a pass flag"
            );
        }
    }

    #[test]
    fn newly_added_static_probes_are_partial_and_never_claim_pass() {
        let registry = MechanismRegistry::builtin();
        for criterion_id in [
            "1.6", "3.3", "4.12", "4.13", "8.7", "10.9", "10.12", "10.13", "11.3", "11.8", "11.11",
            "12.8", "12.9", "12.10", "12.11", "13.3", "13.10", "13.11", "13.12",
        ] {
            let mechanism = registry
                .probe_for(criterion_id)
                .unwrap_or_else(|| panic!("{criterion_id} needs a registered probe"));
            assert_eq!(
                mechanism.coverage,
                rgaa_core::catalog::AxeCoverage::Partial,
                "{criterion_id}"
            );
            assert!(
                !mechanism
                    .outcomes
                    .contains(&rgaa_core::registry::Outcome::Pass),
                "{criterion_id} cannot pass on partial browser evidence"
            );
            assert!(GapFixRules::snippets().contains_key(criterion_id));
        }
    }

    #[test]
    fn review_outcome_is_kept_as_a_human_review_result() {
        let result = parse_one(
            "1.6",
            json!({"outcome":"review", "details":"complex image candidate", "reason":"human judgement", "nodes":1}),
        )
        .expect("review observation should be retained");
        assert_eq!(result.status, CriterionStatus::NeedsReview);
        assert_eq!(result.source, "gap-fix");
        assert!(result
            .justification
            .as_deref()
            .unwrap_or_default()
            .contains("human judgement"));
    }

    #[test]
    fn keyboard_trap_is_fail_but_a_clean_bounded_run_stays_review() {
        let trapped = GapFixRules::parse_keyboard_observation(
            "incomplete",
            &["keyboard-trap".to_string()],
            3,
        );
        assert_eq!(trapped["12.9"].status, CriterionStatus::Fail);
        assert_eq!(trapped["12.8"].status, CriterionStatus::NeedsReview);

        let clean = GapFixRules::parse_keyboard_observation("complete", &[], 4);
        assert_eq!(clean["12.9"].status, CriterionStatus::NeedsReview);
        assert_eq!(clean["12.8"].status, CriterionStatus::NeedsReview);
        assert!(clean["12.8"]
            .justification
            .as_deref()
            .unwrap_or_default()
            .contains("4"));

        let not_executable = GapFixRules::parse_keyboard_observation("not_executable", &[], 0);
        assert_eq!(not_executable["12.8"].status, CriterionStatus::NotTested);
        assert_eq!(not_executable["12.9"].status, CriterionStatus::NotTested);
        assert!(not_executable["12.8"]
            .justification
            .as_deref()
            .unwrap_or_default()
            .contains("not executable under Obscura; see #29"));
        assert!(not_executable["12.9"]
            .justification
            .as_deref()
            .unwrap_or_default()
            .contains("not executable under Obscura; see #29"));
    }

    #[test]
    fn failed_initial_focus_read_is_not_reported_as_zero_observed_elements() {
        let failed = GapFixRules::parse_keyboard_observation(
            "incomplete",
            &["keyboard-focus-observation-failed".to_string()],
            0,
        );

        assert_eq!(failed["12.8"].status, CriterionStatus::NotTested);
        assert_eq!(failed["12.9"].status, CriterionStatus::NotTested);
        assert!(failed["12.8"]
            .justification
            .as_deref()
            .unwrap_or_default()
            .contains("no keyboard observation was made"));
    }

    #[test]
    fn rejected_tab_dispatch_is_not_reported_as_a_keyboard_observation() {
        let result = GapFixRules::parse_keyboard_observation(
            "incomplete",
            &["keyboard-tab-dispatch-failed".to_string()],
            0,
        );
        assert_eq!(result["12.8"].status, CriterionStatus::NotTested);
        assert_eq!(result["12.9"].status, CriterionStatus::NotTested);
    }

    #[test]
    fn focus_loss_before_any_observation_is_not_reported_as_review() {
        let result = GapFixRules::parse_keyboard_observation(
            "incomplete",
            &["keyboard-focus-lost".to_string()],
            0,
        );
        assert_eq!(result["12.8"].status, CriterionStatus::NotTested);
        assert_eq!(result["12.9"].status, CriterionStatus::NotTested);
        assert!(result["12.8"]
            .justification
            .as_deref()
            .unwrap_or_default()
            .contains("no keyboard observation was made"));

        let partial = GapFixRules::parse_keyboard_observation(
            "incomplete",
            &["keyboard-focus-lost".to_string()],
            2,
        );
        assert_eq!(partial["12.8"].status, CriterionStatus::NeedsReview);
    }

    #[test]
    fn partial_keyboard_observation_does_not_claim_that_nothing_was_observed() {
        let result = GapFixRules::parse_keyboard_observation(
            "incomplete",
            &["keyboard-focus-observation-failed".to_string()],
            2,
        );
        assert_eq!(result["12.8"].status, CriterionStatus::NeedsReview);
        assert!(result["12.8"]
            .justification
            .as_deref()
            .unwrap_or_default()
            .contains("observed 2"));
    }

    /// A snapshot inventory must not restore the old reflow verdict based on
    /// comparing scrollWidth to a hardcoded 320 without resizing the viewport.
    /// Actual JavaScript behavior is covered in tests/js/control_probe_regressions.js.
    #[test]
    fn reflow_snapshot_is_registered_as_review_only() {
        assert!(GapFixRules::snippets().contains_key("10.11"));
        let probe = MechanismRegistry::builtin()
            .probe_for("10.11")
            .expect("reflow inventory must be registered");
        assert_eq!(probe.coverage, rgaa_core::catalog::AxeCoverage::Partial);
        assert_eq!(probe.outcomes, vec![rgaa_core::registry::Outcome::Review]);
        let result = parse_one(
            "10.11",
            json!({"outcome": "review", "reason": "320px viewport not emulated", "nodes": 1}),
        )
        .expect("reflow inventory must remain reviewable");
        assert_eq!(result.status, CriterionStatus::NeedsReview);
    }

    /// A mechanism that covers part of a criterion may report a violation, and that
    /// violation stands — evidence of a failure is evidence whatever the coverage
    /// (#202 AC2).
    #[test]
    fn a_partial_mechanism_still_fails_its_criterion() {
        let result = parse_one(
            "11.5",
            json!({"pass": false, "details": "2 ungrouped field group(s)", "nodes": 2}),
        )
        .expect("a violation must produce a result");

        assert_eq!(result.status, CriterionStatus::Fail);
        assert_eq!(result.source, "gap-fix");
        assert_eq!(result.violations.len(), 1);
        assert_eq!(result.violations[0].rule_id, "gap-fix-11.5");
        assert_eq!(result.violations[0].nodes_affected, 2);
        assert!(
            result
                .justification
                .as_deref()
                .is_some_and(|j| j.contains("ungrouped")),
            "the mechanism's own finding must survive into the justification"
        );
    }

    /// The #202 guard, and the whole point of AC3: a mechanism covering 2 of a
    /// criterion's 4 tests finding nothing does not make the criterion conform, so it
    /// must not emit a criterion-level `Pass`. The criterion is left to the pipeline's
    /// fallback instead.
    #[test]
    fn a_partial_mechanism_never_passes_its_criterion() {
        for criterion_id in ["10.1", "11.5", "1.9", "6.1"] {
            assert!(
                !GapFixRules::covers_whole_criterion(criterion_id),
                "{criterion_id} covers only part of its criterion"
            );
            let result = parse_one(
                criterion_id,
                json!({"pass": true, "details": "nothing found", "nodes": 0}),
            );
            assert!(
                result.is_none(),
                "{criterion_id} has partial coverage, yet a clean run produced {:?}",
                result.map(|r| r.status)
            );
        }
    }

    /// The counterpart: a mechanism that does decide its whole criterion keeps
    /// asserting `Pass`, so this change moves no existing verdict.
    #[test]
    fn a_complete_mechanism_still_passes_its_criterion() {
        let result = parse_one(
            "2.1",
            json!({"pass": true, "details": "0 iframes without title", "nodes": 0}),
        )
        .expect("a complete-coverage criterion must still produce a Pass");

        assert_eq!(result.status, CriterionStatus::Pass);
        assert!(result.violations.is_empty());
        assert!(GapFixRules::covers_whole_criterion("2.1"));
    }

    /// A criterion nobody declared is partial, so forgetting to declare coverage
    /// cannot accidentally claim conformance.
    #[test]
    fn an_undeclared_criterion_defaults_to_partial() {
        assert!(!GapFixRules::covers_whole_criterion("99.99"));
        assert!(parse_one("99.99", json!({"pass": true, "details": "", "nodes": 0})).is_none());
    }

    /// Malformed JS output must not read as conformance: a missing `pass` key is
    /// treated as a failure with the details preserved, never as a silent `Pass`.
    #[test]
    fn malformed_snippet_output_is_not_a_pass() {
        let result = parse_one("2.1", json!({"details": "snippet threw"}))
            .expect("malformed output still produces a result");
        assert_eq!(result.status, CriterionStatus::Fail);
        assert_eq!(result.violations[0].nodes_affected, 0);
    }

    /// Invariant "no active mechanism without a registry entry" (spec §5): every
    /// snippet that runs has a registry probe, and every registry probe has a snippet,
    /// so the registry can neither under- nor over-claim what the audit executes.
    #[test]
    fn snippets_and_registry_probes_are_the_same_set() {
        let registry = MechanismRegistry::builtin();
        let snippets = GapFixRules::snippets();
        let unregistered: Vec<&String> = snippets
            .keys()
            .filter(|id| registry.probe_for(id).is_none())
            .collect();
        assert!(
            unregistered.is_empty(),
            "active gap-fix snippets with no registry entry: {unregistered:?}"
        );
        let orphans: Vec<&str> = registry
            .mechanisms()
            .iter()
            .filter(|m| {
                !matches!(
                    m.kind,
                    rgaa_core::MechanismKind::AxeNative | rgaa_core::MechanismKind::Site
                )
            })
            .filter(|m| !snippets.contains_key(&m.criterion))
            .map(|m| m.id.as_str())
            .collect();
        assert!(
            orphans.is_empty(),
            "registry probes with no gap-fix snippet: {orphans:?}"
        );
    }

    // --- Three-outcome contract (#262, spec §2) ---------------------------------

    /// `review` keeps the probe's attachments and lands the criterion in
    /// `needs_review`, with the reason carried in both the justification (HTML
    /// report) and the violation description (SARIF/JUnit findings).
    #[test]
    fn a_review_outcome_keeps_its_attachments_and_needs_review() {
        let result = parse_one(
            "12.9",
            json!({"outcome": "review", "reason": "moteur absent", "details": "3 focusable", "nodes": 3}),
        )
        .expect("a review outcome must produce a result");

        assert_eq!(result.status, CriterionStatus::NeedsReview);
        assert_eq!(result.source, "gap-fix");
        assert_eq!(result.violations.len(), 1);
        assert_eq!(result.violations[0].nodes_affected, 3);
        assert!(result.violations[0].description.contains("moteur absent"));
        assert!(result.violations[0].description.contains("3 focusable"));
        let justification = result
            .justification
            .expect("review carries a justification");
        assert!(justification.contains("moteur absent"));
        assert!(justification.contains("3 focusable"));
    }

    /// A review without a reason still reviews; it just has no reason to show.
    #[test]
    fn a_review_without_reason_still_needs_review() {
        let result = parse_one(
            "12.9",
            json!({"outcome": "review", "details": "x", "nodes": 1}),
        )
        .expect("result");
        assert_eq!(result.status, CriterionStatus::NeedsReview);
        assert!(result.justification.is_some_and(|j| j.contains('x')));
    }

    /// `review` is allowed for partial and complete mechanisms alike: it makes no
    /// verdict, so coverage does not gate it.
    #[test]
    fn review_is_not_gated_by_coverage() {
        for id in ["2.1", "99.99"] {
            let result = parse_one(id, json!({"outcome": "review", "reason": "r"}))
                .expect("review always yields a result");
            assert_eq!(result.status, CriterionStatus::NeedsReview);
        }
    }

    /// An explicit `fail` outcome behaves exactly like `pass: false`.
    #[test]
    fn an_explicit_fail_outcome_fails() {
        let result = parse_one(
            "11.5",
            json!({"outcome": "fail", "details": "2 bad", "nodes": 2}),
        )
        .expect("result");
        assert_eq!(result.status, CriterionStatus::Fail);
        assert_eq!(result.violations[0].nodes_affected, 2);
    }

    /// An explicit `pass` outcome from a partial mechanism is ignored, like
    /// `pass: true`; from a complete one it passes.
    #[test]
    fn an_explicit_pass_outcome_obeys_coverage() {
        assert!(parse_one("11.5", json!({"outcome": "pass"})).is_none());
        let result = parse_one("2.1", json!({"outcome": "pass"})).expect("complete passes");
        assert_eq!(result.status, CriterionStatus::Pass);
    }

    /// The outcome wins over a contradictory legacy `pass` flag.
    #[test]
    fn outcome_takes_precedence_over_the_pass_flag() {
        let result = parse_one(
            "2.1",
            json!({"outcome": "review", "pass": true, "reason": "r"}),
        )
        .expect("result");
        assert_eq!(result.status, CriterionStatus::NeedsReview);
    }

    /// An unrecognised outcome must never read as conformance: it becomes a review
    /// that names the bad value.
    #[test]
    fn an_unknown_outcome_degrades_to_review() {
        let result = parse_one("2.1", json!({"outcome": "maybe", "pass": true})).expect("result");
        assert_eq!(result.status, CriterionStatus::NeedsReview);
        assert!(result.justification.is_some_and(|j| j.contains("maybe")));
    }

    /// Legacy snippets (no `outcome`) are untouched.
    #[test]
    fn legacy_contract_is_unchanged() {
        let fail = parse_one("2.1", json!({"pass": false, "details": "d", "nodes": 4})).expect("r");
        assert_eq!(fail.status, CriterionStatus::Fail);
        assert_eq!(fail.justification.as_deref(), Some("gap-fix mechanism: d"));
    }

    /// The coverage the registry declares is exactly what the pre-registry
    /// `COMPLETE_COVERAGE` constant said (#261: no verdict moves) — à des exceptions
    /// près, assumées : 1.1 et 1.2 en sont sorties (#366). Pour 1.1, la sonde ne regardait
    /// que `img:not([alt])`, et le silence d'une sonde qui ignore `<canvas>` et `<embed>`
    /// ne prouve rien. Pour 1.2, le caractère décoratif d'une image ne se lit pas dans le
    /// balisage : la sonde ne rend plus de `pass` du tout, sur aucun des six porteurs.
    /// 12.7 en est sortie aussi : le repérage de texte ne regarde jamais qu'une seule
    /// page, et 12.7.2 porte sur la cohérence à travers tout un ensemble de pages. 3.2 en
    /// est sortie aussi : le snippet renvoie `pass: true` sans condition, et 3.2.5 comme
    /// `color-contrast` (#371) échappent de toute façon à ce qu'une sonde JS peut trancher.
    /// 6.1 en est sortie aussi (#546) : la sonde ignore les intitulés présents mais non
    /// explicites, son silence ne prouve rien.
    #[test]
    fn migrated_probe_coverage_matches_the_former_constant() {
        const FORMER: &[&str] = &["2.1", "8.3", "8.5", "10.2", "10.14", "11.1", "11.4"];
        for id in GapFixRules::snippets().keys() {
            assert_eq!(
                GapFixRules::covers_whole_criterion(id),
                FORMER.contains(&id.as_str()),
                "coverage of probe {id} changed in the migration"
            );
        }
    }
}
