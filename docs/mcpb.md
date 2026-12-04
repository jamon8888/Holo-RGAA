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

## Installer

Ouvrir le `.mcpb` correspondant à la plateforme dans Claude Desktop, choisir explicitement le répertoire des sources et celui de sortie, puis choisir le fournisseur LLM. Le fournisseur local `ollama` est présélectionné ; renseigner un modèle, et une URL pour `custom`. La clé est sensible et reste vide pour les fournisseurs locaux. Réinstaller manuellement le paquet pour une mise à jour. Le plugin Claude Code et `install.sh` restent les replis pour les clients qui n’acceptent pas les extensions.

## Limites connues

`path_guard` canonicalise les chemins avant de vérifier leur confinement : un `..` qui sort du répertoire autorisé est rejeté, comme les chemins qui sortent par un lien symbolique. Les liens symboliques qui sortent de la racine autorisée sont rejetés pour les entrées ; les symlinks et hard links déjà présents sont rejetés pour les destinations contrôlées. Les fichiers source doivent être réguliers, faire au plus 2 Mio et avoir un type pris en charge.

Cela ne garantit pas l’accès après validation : un processus local du même utilisateur système que Claude Desktop peut remplacer un composant du chemin entre le contrôle et la lecture ou l’écriture de l’extension. La validation et l’accès sont deux opérations par chemin ; les rendre atomiques demanderait d’effectuer l’accès relativement à un descripteur de répertoire, avec une solution multi-plateforme. L’exposition est limitée au poste local, au compte système qui exécute Claude Desktop et à l’extension Desktop. La piste de correction est `openat`/`O_NOFOLLOW` sur Unix ou `cap-std` pour une abstraction multi-plateforme. Suivi : [issue #603](https://github.com/jamon8888/Holo-RGAA/issues/603), signalée avec la [PR #597](https://github.com/jamon8888/Holo-RGAA/pull/597).

## À vérifier manuellement

- Installation, configuration des dossiers et appel réel des outils dans Claude Desktop sur Windows, macOS Intel et macOS Apple Silicon ; prise en charge Linux Desktop à confirmer.
- Signature et éventuelles exigences de notarisation par plateforme : les paquets ne sont pas signés.
