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

## À vérifier manuellement

- Installation, configuration des dossiers et appel réel des outils dans Claude Desktop sur Windows, macOS Intel et macOS Apple Silicon ; prise en charge Linux Desktop à confirmer.
- Signature et éventuelles exigences de notarisation par plateforme : les paquets ne sont pas signés.
