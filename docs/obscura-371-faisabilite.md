# Faisabilité — écarts DOM/CSSOM/Canvas d’Obscura (#371)

**Part of #371 — note de faisabilité, sans changement du binaire épinglé.**

## Constat et périmètre vérifié

Le pin du dépôt est Obscura **0.2.4**, à la révision amont **1fccab2c1ecd0f7eadc16d7a520ba227f9e7f782**. Le clone de travail a été fait dans /tmp/obscura-371-scratch/obscura, tag v0.2.4, sans modification ni publication chez l’amont.

Le build ciblé est faisable ici : cargo check -p obscura-js --features render a terminé en environ 2 minutes, 341 crates, avec 6 avertissements, et environ 2,4 Go de cible. V8 est fourni par deno_core/son artefact précompilé pour l’hôte ; aucune compilation manuelle de V8 n’a été nécessaire. Le disque est resté sous la limite de 10 Go.

Les points d’entrée observés sont crates/obscura-render/src/paint.rs::non_geometric_computed_style pour le CSSOM, crates/obscura-js/js/bootstrap.js pour les interfaces DOM de table, et bootstrap.js::CanvasRenderingContext2D pour le Canvas.

## Résultat par cause

| Cause | Faisabilité amont | Estimation | Conséquence résiduelle avec le shim Holo (#456) |
|---|---|---:|---|
| A — valeurs CSSOM initiales | Petite correction dans le snapshot calculé. Le renderer conserve déjà les états par défaut (None/valeurs par défaut) ; le CSSOM les omet. Le diff ci-dessous renvoie les quatre valeurs initiales quand aucun état auteur ne les remplace. Il reste à sérialiser complètement les cas non initiaux avant d’en faire une correction de conformité générale. | 0,5–1 j | Le faux « image de fond » ne devient pas un faux Pass : le collecteur traite "" comme inconnu, et renvoie review si l’absence d’image n’est pas prouvée. Le calcul des couleurs sur les cas simples existe dans Holo. Le CSSOM amont reste non conforme tant que le correctif n’y est pas livré. |
| B — rendu texte Canvas | Changement de moteur, pas une correction locale. fillText dessine actuellement une grille pseudo-aléatoire de 5×7 par caractère, avance constante, et measureText retourne 6 × taille × nombre de caractères. Il faut intégrer shaping, fontes et métriques, puis respecter baseline/alignement/transform/clipping et cohérence avec getImageData. | 2–4 semaines, avec validation de parité | Le shim de #456 contourne Canvas pour le texte DOM qu’il peut mesurer, via styles calculés et ratio WCAG en Rust. Il ne répare pas axe.commons.text.isIconLigature ni la règle axe color-contrast d’origine; il ne voit pas le texte peint dans un <canvas>. L’incertitude de fond, d’image, filtre, opacité ou composition reste classée review, jamais fail fabriqué. |
| C — DOM des tableaux | Faisable, mais multi-interface : classes HTMLTableElement, HTMLTableRowElement, HTMLTableCellElement, collections, index, sections et réflexion des spans. Le diff ci-dessous est une sonde minimale (rows/tBodies/caption/cells/index/spans) ; la conformité complète demande aussi les collections vivantes, les insertions/suppressions, sectionRowIndex, createTHead/createTFoot/createCaption, et les bornes de réflexion exactes. | 2–4 j | Non corrigée par #456. td-headers-attr, th-has-data-cells et td-has-header (les trois règles mappées à 5.7 dans axe_mapper.rs) restent dépendants des APIs DOM de tableau manquantes et peuvent rendre incomplete. |

### Alternative côté Holo pour B

Oui pour le texte DOM ordinaire : c’est précisément la voie de #456, qui collecte couleur, fond, taille/poids et distinction des liens via CDP, puis calcule côté Rust sans appeler le canvas d’axe. Cela couvre le risque de faux pass/faux fail en produisant review quand la mesure n’est pas sûre. Cela ne peut pas reconstruire les glyphes dessinés dans un canvas ni rendre fiable l’API publique Canvas d’Obscura.

## Fixtures du dépôt sous Obscura 0.2.4

Le binaire local /srv/pierre/.local/bin/obscura rapporte bien obscura 0.2.4. Les tests ciblés ont été lancés avec RUN_E2E=1 RGAA_E2E_REQUIRED=1 sur criterion_3_2_coverage, criterion_10_6_coverage et criterion_5_7_coverage; résultat : **7/7 passés**, 0 ignoré, après compilation des crates ciblées en 3 min 32 s. Sont passés : contraste sur fond image → review, rgba composé → fail, fond opaque absent → review, opacité/filtre/blend/position → review; 10.6 ne passe jamais sur un lien distingué par la couleur seule; 5.7 ne passe pas sur silence seul (le témoin headers pendant reste incomplete selon le test). Ces assertions valident les sorties après le shim; elles ne constituent pas une nouvelle mesure « sans shim » des causes racines.

## Correctifs exploratoires préparés

Clone/tag/révision : /tmp/obscura-371-scratch/obscura, v0.2.4, 1fccab2c1ecd0f7eadc16d7a520ba227f9e7f782. Les diff ci-dessous sont des POC locaux, non appliqués au dépôt Holo-RGAA et non soumis à l’amont. A a un test Rust ciblé ; C a un test runtime ciblé. Ils ne prétendent pas couvrir toute la spec CSSOM/HTML.

### A — valeurs calculées par défaut

Diff du snapshot de style calculé :

    if style.background_image.is_none()
        && style.background_gradient_layers.is_empty()
        && style.background_gradient.is_none()
        && style.background_radial_gradient.is_none()
        && style.background_conic_gradient.is_none()
    {
        out.insert("background-image", "none".to_string());
    }
    if style.background_position == crate::BackgroundPosition::default() {
        out.insert("background-position", "0% 0%".to_string());
    }
    if style.background_repeat.is_none() {
        out.insert("background-repeat", "repeat".to_string());
    }
    if style.background_size.is_none()
        && style.background_size_expression.is_none()
        && style.background_size_fit.is_none()
    {
        out.insert("background-size", "auto".to_string());
    }

Test ajouté dans obscura-render/paint.rs :

    #[test]
    fn computed_style_exposes_initial_background_longhands() {
        let tree = parse_html(r#"<div id="plain">text</div>"#);
        let plain = tree.get_element_by_id("plain").unwrap();
        let mut resources = RenderResourceCache::default();
        let prepared =
            prepare_dom(&tree, (320.0, 200.0), None, &mut resources).expect("prepared render");
        let computed = prepared.computed_style(plain).expect("computed style");
        assert_eq!(computed.get("background-image").map(String::as_str), Some("none"));
        assert_eq!(computed.get("background-position").map(String::as_str), Some("0% 0%"));
        assert_eq!(computed.get("background-repeat").map(String::as_str), Some("repeat"));
        assert_eq!(computed.get("background-size").map(String::as_str), Some("auto"));
    }

### C — interfaces table et test de relation

Le POC ajoute des prototypes spécialisés et les sélectionne dans _elementClassFor et _elementClassForKnownName : HTMLTableElement.rows/tBodies/caption, HTMLTableRowElement.cells/rowIndex, HTMLTableCellElement.cellIndex/colSpan/rowSpan. Test proposé/exécuté : table à deux lignes, une cellule colspan=2 rowspan=0, caption, et instanceof des trois interfaces. Extrait de diff (le test couvre deux lignes, le caption, les spans et les interfaces) :

    globalThis.HTMLTableElement = class HTMLTableElement extends Element {
      get rows() {
        const rows = this.querySelectorAll("tr");
        return HTMLCollection._from(Array.from(rows).filter(row => {
          for (let p = row.parentElement; p && p !== this; p = p.parentElement)
            if (p.localName === "table") return false;
          return true;
        }));
      }
      get tBodies() { return HTMLCollection._from(Array.from(this.children).filter(el => el.localName === "tbody")); }
      get caption() { return Array.from(this.children).find(el => el.localName === "caption") || null; }
    };
    globalThis.HTMLTableRowElement = class HTMLTableRowElement extends Element {
      get cells() { return HTMLCollection._from(Array.from(this.children).filter(el => el.localName === "td" || el.localName === "th")); }
      get rowIndex() {
        let table = this.parentElement;
        while (table && table.localName !== "table") table = table.parentElement;
        return table ? Array.from(table.rows).indexOf(this) : -1;
      }
    };
    function _parseTableSpan(value, fallback, max, zeroAllowed) {
      const digits = String(value ?? "").replace(/^[\t\n\f\r ]+|[\t\n\f\r ]+$/g, "");
      if (!/^[0-9]+$/.test(digits)) return fallback;
      const parsed = Number(digits);
      if (!Number.isFinite(parsed)) return max;
      const bounded = Math.min(parsed, max);
      return zeroAllowed ? bounded : Math.max(1, bounded);
    }
    globalThis.HTMLTableCellElement = class HTMLTableCellElement extends Element {
      get cellIndex() {
        const row = this.parentElement;
        return row instanceof HTMLTableRowElement ? Array.from(row.cells).indexOf(this) : -1;
      }
      get colSpan() { return _parseTableSpan(this.getAttribute("colspan"), 1, 1000, false); }
      get rowSpan() { return _parseTableSpan(this.getAttribute("rowspan"), 1, 65534, true); }
    };

Test dans obscura-js/src/runtime.rs :

    let out = rt.evaluate(r#"(() => {
      const table = document.getElementById('t'), row = table.rows[0], cell = row.cells[1];
      return [table.rows.length, table.tBodies.length, table.caption.textContent,
        row.cells.length, row.rowIndex, cell.cellIndex, cell.colSpan, cell.rowSpan,
        document.createElement('table') instanceof HTMLTableElement,
        document.createElement('tr') instanceof HTMLTableRowElement,
        document.createElement('td') instanceof HTMLTableCellElement];
    })()"#).unwrap();
    assert_eq!(out, serde_json::json!([2, 1, "Data", 2, 0, 1, 2, 0, true, true, true]));
    let edge_cases = rt.evaluate(r#"(() => {
      const parent = document.createElement('div'), orphan = document.createElement('td');
      parent.appendChild(orphan);
      const cell = document.createElement('td');
      cell.setAttribute('colspan', '2junk');
      const badColSpan = cell.colSpan;
      cell.setAttribute('colspan', '1001');
      const cappedColSpan = cell.colSpan;
      cell.setAttribute('rowspan', '2junk');
      const badRowSpan = cell.rowSpan;
      cell.setAttribute('rowspan', '65535');
      const cappedRowSpan = cell.rowSpan;
      return [orphan.cellIndex, badColSpan, cappedColSpan, badRowSpan, cappedRowSpan];
    })()"#).unwrap();
    assert_eq!(edge_cases, serde_json::json!([-1, 1, 1000, 1, 65534]));

Le branchement des trois classes dans _elementClassFor et _elementClassForKnownName fait également partie du diff. Le POC reste incomplet : les collections doivent devenir vivantes, et les setters ainsi que les autres règles de réflexion des attributs doivent être complétés avant livraison amont. Le parseur ci-dessus rejette désormais les suffixes non numériques et applique les valeurs par défaut/plafonds testés.

## Recommandation

**Rester sur le contournement Holo pour l’instant.** Il est déjà épinglé aux garde-fous conservateurs de #456 et évite les deux conclusions erronées les plus dommageables pour le texte DOM. Ne pas épingler un fork : cela transférerait à Holo le coût de maintenance d’un moteur Canvas et de plusieurs API DOM. Préparer ensuite une PR amont limitée à A et C, accompagnée de tests de conformité, si l’amont accepte ces corrections; traiter B comme chantier séparé et ne pas en faire un préalable au comportement de sûreté déjà livré.

## Brouillon de ticket amont (ne pas envoyer sans accord)

**Titre :** CSSOM computed style omits initial background-* values

**Corps :**
getComputedStyle(element).backgroundImage/backgroundPosition/backgroundRepeat/backgroundSize return the empty string when the author has not specified these properties. CSSOM should expose the initial computed values none, 0% 0%, repeat, and auto. This affects axe-core consumers that distinguish an absent background image from an unknown value. Please add a regression test for an unstyled element and preserve serialization of explicitly authored background values.

## Brouillon de PR amont (ne pas envoyer sans accord)

**Titre :** fix(render): expose initial background CSSOM values

**Corps :**
Return the CSS initial values for the four omitted background longhands from the computed-style snapshot, while preserving authored values. Add a regression test for an element without background declarations.

This is a draft proposal only; no upstream issue, PR, comment, or fork was created.

