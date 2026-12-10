# Protocole de calibration — référence opérationnelle

Résumé réutilisable, issu de [#354](https://github.com/jamon8888/Holo-RGAA/issues/354),
[#339](https://github.com/jamon8888/Holo-RGAA/issues/339) et
[#341](https://github.com/jamon8888/Holo-RGAA/issues/341). Le détail des contrôles —
re-vérification à l'aveugle, collinéarité, test-retest, budget, état par lot — est dans
[`docs/specs/calibration-protocol.md`](../specs/calibration-protocol.md) ; l'outillage est
décrit dans [`tools/calibration/README.md`](../../tools/calibration/README.md). Aucune
mesure n'est ajoutée ici : les chiffres cités proviennent de l'issue #354.

## Champ

La calibration mesure l'accord d'un modèle avec un étiquetage humain sur une **famille de
preuve**, non sur chaque test. Un test est *Assisté*, non calibré, par défaut ; il devient
*Assisté calibré* quand sa famille est calibrée. Aucune fiabilité ne peut être annoncée
dans un rapport pour une famille non calibrée.

Elle ne mesure pas la chaîne technique : l'extraction de l'alternative et le rendu de
l'image diffèrent selon l'élément porteur. Une panne silencieuse à ce niveau produit un
étiquetage de données vides sans que rien ne le signale ; elle est vérifiée par des
fixtures déterministes en CI (§4), pas par une campagne humaine.

## 1. Règle non négociable : justification sur chaque carte

**Chaque carte reçoit un verdict ET une justification, « pertinente » comprise.**

Quand la justification était facultative, le verdict ne portait aucune information propre :
`phi(justification, verdict) = −1,000 sur 39 cartes` — toute carte commentée était
« non pertinente », toute carte sans commentaire « pertinente », et une ancre
**factuellement fausse** avait été acceptée sans un mot. Le signal réel était donc « ai-je
pris la peine d'écrire », pas le critère.

Effet du correctif sur les mêmes cartes : ancres **3/4 → 4/4**, et les quatre écarts qui
avaient fait tomber l'ADR 0001 se sont tous retournés avec un motif précis.

Écrire quelque chose ne suffit pas : la justification doit **dire pourquoi** — citer une
valeur, un élément, une relation vérifiée pour une carte favorable ; dire ce qui manque ou
ce qui est faux pour une carte défavorable. La feuille d'étiquetage bloque l'export tant
qu'une carte n'a pas sa justification (longueur minimale définie par `sheet.py`).

## 2. Composition minimale d'un lot

| Exigence | Règle | Fondement (issue #354) |
|---|---|---|
| taille | assez de cartes pour que l'IC95 dégage le repère trivial ; minimum opérationnel : **36 cartes** (protocole détaillé §3) | 39 cartes ont donné **IC95 [70 % ; 93 %]** |
| verdicts attendus | **équilibrés** ; repère trivial plafonné à **60 %** (protocole détaillé §3) | lot C à **71 %** de repère trivial : trop déséquilibré pour discriminer ; lot D à **59 %** : discriminant |
| ancres | **≥ 4**, dont **une factuellement fausse** | c'est l'ancre fausse qui a révélé le défaut de protocole |
| étiqueteurs | **2**, en aveugle l'un de l'autre | un second étiqueteur reste requis pour établir que le critère est celui de la profession |

Le **repère trivial** est le score du meilleur verdict constant ; il est publié avec chaque
mesure. L'**IC95** est l'intervalle de Wilson, le **kappa** celui de Cohen. Un lot est
vérifié avant étiquetage pour sa composition, puis après pour ses justifications et son
accord (§5).

## 3. Les cinq familles de preuve

Tableau de l'issue #354 :

| Famille | Tests | Technique | État |
|---|---|---|---|
| alternative d'image | 1.3.x | VLM | **calibrée** — 33/39 = 85 %, kappa 0,68 |
| description détaillée | 1.7.x | VLM | à calibrer |
| transcription et sous-titres | 4.2.1, 4.4.1 | LLM texte seul | à calibrer |
| audiodescription | 4.6.x, 4.9.1 | audio + LLM | à calibrer |
| résumé et libellé | 5.2.1, 5.5.1, 8.6.1, 11.7.1, 11.8.3 | LLM texte seul | à calibrer |

Budget : **~200 cartes, ~5 h d'étiquetage, à doubler pour le second étiqueteur**. Une seule
famille est calibrée aujourd'hui ; le protocole et l'outillage ne produisent ni les mesures
manquantes ni les étiquettes. Les évolutions d'état propres à chaque lot sont suivies dans
le §8 du protocole détaillé.

## 4. Fixtures d'extraction par élément porteur — déterministes, sans étiquetage

Sept porteurs, dont l'alternative et l'image rendue diffèrent : `<img>`, `<area>` dans une
`<map>`, `<input type="image">`, `<object>` (contenu interne), `<embed>`, `<svg>`
(`<title>`/`<desc>`), `<canvas>` (contenu de replacement).

Chaque porteur a sa fixture : **alternative correctement extraite**, **image rendue et
transmise au modèle non vide**, et **cas d'absence d'alternative** distinct d'un échec
d'extraction. La suite tourne en CI à chaque commit : le défaut des 64 octets de
`rgaa-holo` ([#353](https://github.com/jamon8888/Holo-RGAA/pull/353)) rejetait toute image
réelle et n'aurait été trouvé par aucune campagne d'étiquetage. Voir
`rgaa-rs/crates/rgaa-obscura/tests/alt_carriers.rs`.

## 5. Seuil d'admission d'un modèle

| Condition | Seuil |
|---|---|
| ancres | **4/4** |
| accord | au-dessus du repère trivial, **intervalles disjoints** |
| faux « pertinent » | **≤ 10 %** des alternatives rejetées |

`swift-1.5-27b` passe les deux premières, échoue la troisième à **19 %** : admis en
*Assisté*, pas au-delà. `gemma4:e2b` échoue la deuxième et se disqualifie seul. Aucune
passerelle n'est épinglée. L'admission complète est calculée par `score.py`.

L'auditeur voit la preuve (vignette, extrait du contexte, texte de l'alternative) et les
deux conditions structurées — complétude vis-à-vis de l'image (oui / non / sans objet) et
cohérence avec le contexte (oui / non) — chacune motivée, **sans verdict**. Le verdict
reste calculé en interne pour ordonner la file de revue ; il n'est ni affiché, ni
déterminant pour le statut.

## 6. Vérifier un lot

Depuis `tools/calibration/` :

```bash
# composition seule, avant étiquetage : taille/IC95, équilibre, ancres
python3 validate_lot.py --key lot/key.json

# après étiquetage : + couverture, justification partout, kappa et IC95
python3 validate_lot.py --key lot/key.json --labels etiquettes.json
python3 validate_lot.py --key lot/key.json --labels etiquettes.json --labels2 etiquettes2.json

# tests du vérificateur, sur un lot jouet
python3 -m unittest test_validate_lot -v
```

Les contrôles bloquants sont la taille, l'équilibre, les ancres, la couverture et la
justification. L'accord et le kappa sont **affichés, non jugés** : un écart entre
l'humain et la règle est une information sur la règle, pas une faute d'étiquetage. Le
script sort avec un code non nul dès qu'un contrôle bloquant échoue.
