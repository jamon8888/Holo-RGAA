# SkillEvaluator Tier 2 et Tier 3

Le catalogue et les tâches sont exclusivement composés de skills publiques et de
fixtures locales fictives. `evals/tasks/golden-accounts.json` ne contient aucune
donnée de compte client ; il ne fait que référencer six comptes dorés du corpus.

Le job Tier 2 lance `skillevaluator==1.3.1` avec `--catalog` et publie le rapport
de recouvrement comme artefact de revue de PR. Le job Tier 3 compare chaque plugin
avec et sans plugin sur ces tâches, avec `holo-mcp` déclaré dans
`environment/mcp_servers.toml`. Tier 3 est volontairement non bloquant jusqu'à
l'établissement d'une référence (ADR 0006).

L'outil n'est pas installé dans l'environnement de développement hors ligne ;
seule la configuration et le workflow CI sont donc vérifiables localement.
