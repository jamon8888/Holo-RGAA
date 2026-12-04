# Extension Claude Desktop

Le paquet contient `rgaa-mcp` et les deux exécutables Obscura (`obscura` et `obscura-worker`). Les archives de modèles locaux ne sont pas incluses. Les sources restent locales ; les évaluations configurées avec un fournisseur distant lui transmettent les données envoyées à l’outil.

## Construire

Télécharger dans un même dossier les archives et sommes SHA-256 de la release `rgaa-rs-<version>-<cible>`, ainsi que les archives Obscura 0.2.4 suivantes :

| Cible | Archive Obscura |
| --- | --- |
| `x86_64-unknown-linux-gnu` | `obscura-x86_64-linux.tar.gz` |
| `x86_64-apple-darwin` | `obscura-x86_64-macos.tar.gz` |
| `aarch64-apple-darwin` | `obscura-aarch64-macos.tar.gz` |
| `x86_64-pc-windows-msvc` | `obscura-x86_64-windows.zip` |

Le script vérifie les sommes des archives RGAA et le SHA-256 épinglé d’Obscura dans `install.sh` / `install.ps1`, puis écrit un `.mcpb` déterministe par cible. Le mode à blanc n’a besoin ni des archives ni du réseau :

```sh
scripts/test-pack-mcpb.sh
python3 scripts/pack-mcpb.py --dry-run --version latest
python3 scripts/pack-mcpb.py --version latest --release-dir ./dist --output-dir ./dist/mcpb
```

Le manifeste suit le schéma MCPB 0.1 publié par le projet MCPB. Aucun modèle local ni secret n’est versionné.

Le manifeste propose aussi `compte_base_url` et `compte_api_key` facultatifs pour activer le portefeuille Compte de l'agence ; renseigner une URL HTTP(S) et une clé d'API de portée `compte:write`. Ces paramètres sont distincts de `base_url` et `api_key`, qui restent ceux du fournisseur LLM.

## Installer

Ouvrir le `.mcpb` correspondant à la plateforme dans Claude Desktop, choisir explicitement le répertoire des sources et celui de sortie, puis choisir le fournisseur LLM. Le fournisseur local `ollama` est présélectionné ; renseigner un modèle, et une URL pour `custom`. La clé est sensible et reste vide pour les fournisseurs locaux. Réinstaller manuellement le paquet pour une mise à jour. Le plugin Claude Code et `install.sh` restent les replis pour les clients qui n’acceptent pas les extensions.

## Limites connues

`path_guard` rejette les chemins source sortant des racines autorisées ; les fichiers source doivent être réguliers, faire au plus 2 Mio et avoir un type pris en charge. Pour les captures, l’extension ouvre la racine de sortie et écrit relativement à ce descripteur : un remplacement ultérieur d’un sous-dossier par un lien symbolique ne redirige pas l’écriture hors de cette racine. Les destinations symboliques et les fichiers à liens multiples sont refusés.

La lecture des fichiers source reste une validation suivie d’un accès par nom : un processus local du même utilisateur système peut encore remplacer un composant entre ces opérations. Les protections limitent les chemins au moment du contrôle, mais ne rendent pas la lecture atomique. Suivi : [issue #603](https://github.com/jamon8888/Holo-RGAA/issues/603), signalée avec la [PR #597](https://github.com/jamon8888/Holo-RGAA/pull/597).

## À vérifier manuellement

- Installation, configuration des dossiers et appel réel des outils dans Claude Desktop sur Windows, macOS Intel et macOS Apple Silicon ; prise en charge Linux Desktop à confirmer.
- Signature et éventuelles exigences de notarisation par plateforme : les paquets ne sont pas signés.
