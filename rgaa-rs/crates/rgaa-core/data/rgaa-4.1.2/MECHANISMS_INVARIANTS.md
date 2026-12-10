# Mechanisms Invariants

The `mechanisms.toml` file is the declarative registry of all active controls for the Holo-RGAA engine. Four invariants are verified by CI (via `registry_invariants.rs`) to ensure correctness.

## Invariants

### 1. Complete coverage required for `Pass`
- A mechanism declaring `pass` among its outcomes must have **complete coverage** of its criterion.
- A partial control cannot juridically validate a criterion — the build **fails** if this invariant is violated.
- Enforced in `registry_invariants.rs` test: `un mécanisme qui déclare pass parmi ses issues doit avoir une couverture complete ; sinon le build échoue`.

### 2. Fixtures mandatory for non-inherited mechanisms
- Every mechanism **not inherited** must possess both `-pass` and `-fail` fixtures in the test corpus (`rgaa-test-corpus/criteria/`).
- A control that cannot prove it can fail does not exist — the build **fails** without both fixtures.
- Enforced in `registry_invariants.rs` test: `tout mécanisme non hérité doit posséder ses fixtures -pass et -fail dans le corpus, sinon le build échoue`.

### 3. axe-core rule existence
- Every rule cited in the registry must exist in the embedded axe-core version (105 rules mapped, RGAAv4 tagged).
- Prevents "phantom mappings" — rules that exist in the registry but not in the embedded axe-core.
- Enforced in `registry_invariants.rs` test: `toute règle axe-core citée doit exister dans la version embarquée (105 règles cartographiées, étiquettes RGAAv4) — évite les mappings fantômes`.

### 4. Exhaustive inventory
- **No active control can be absent from the registry** — the inventory of the engine's capabilities is exhaustive by construction.
- The build ensures every catalog criterion has a corresponding mechanism.
- Enforced in `registry_invariants.rs` test: `aucun contrôle actif ne peut être absent du registre — l'inventaire des capacités du moteur est exhaustif par construction`.

## Historical Enforcement

- **PR #280** removed 9 false `Pass` verdicts that axe rules could not justify (criteria 1.5, 1.6, 10.2, 10.5, 10.9, 11.4, 13.3, 13.4, 13.5).
- **PR #280** removed the `aria-tab-name` rule from the registry because it was absent from axe-core 4.9.1.

## Files

- **`mechanisms.toml`** (114 mechanisms, 189 fixtures in `rgaa-test-corpus/criteria/`)
- **`registry_invariants.rs`** — CI tests that enforce the 4 invariants
- **`rgaa-test-corpus/criteria/`** — fixture files for each mechanism

## Adding a New Mechanism

To add a new mechanism:
1. Write the probe/script
2. Declare the entry in `mechanisms.toml`
3. Deliver **both** `-pass` and `-fail` fixtures in `rgaa-test-corpus/criteria/`
4. Ensure any cited axe-core rule exists in `axe_rules.json` (105 rules, RGAAv4 tagged)
5. CI will pass only if all 4 invariants are satisfied
