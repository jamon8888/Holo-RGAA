# Instance gérée par agence (DC-9, DC-10, DC-12)

Le script `deploy/instance-agence.sh` exploite une pile API + PostgreSQL dédiée à une agence avec Docker Compose. Chaque identifiant forme un projet Compose, un réseau Docker `internal` et un volume PostgreSQL distincts. PostgreSQL n'expose aucun port. L'API écoute sur localhost pour être placée derrière le reverse proxy TLS de l'hôte.

## Prérequis et limites

- Un hôte OVHcloud dans une région UE autorisée, un projet OVH/OpenStack propre à l'agence et un réseau privé dédié doivent être préparés par l'opérateur dans le Manager OVHcloud. Attacher l'hôte au réseau de l'agence et restreindre SSH et le reverse proxy au strict nécessaire. Le script ne crée pas les ressources OVH/OpenStack : aucun appel OVH spécifique n'est implémenté tant que les droits, quotas, images et commandes du compte réel ne sont pas vérifiés.
- Docker Compose v2 et les images API/PostgreSQL, épinglées par digest, sont requis. L'API du workspace n'est pas encore une image déployable documentée ; vérifier ses variables, migrations, endpoint de santé et port avant tout déploiement. L'exemple transmet `DATABASE_URL`.
- Créer un fichier d'environnement hors dépôt, lisible uniquement par l'opérateur (`chmod 600`), par exemple `/etc/holo/instances/agence-foo.env`. Il doit définir `API_IMAGE`, `POSTGRES_IMAGE`, `POSTGRES_DB`, `POSTGRES_USER`, `POSTGRES_PASSWORD` et `API_PORT`. Ne pas copier de valeurs réelles dans le dépôt ou les tickets.
- Monter `/var/lib/holo/instances` sur un volume chiffré et sauvegardé hors de l'hôte. Le script ne chiffre pas les sauvegardes.

Exemple de lancement, avec l'identifiant non secret de l'agence :

```sh
AGENCY_ID=agence-foo AGENCY_ENV_FILE=/etc/holo/instances/agence-foo.env \
  sh deploy/instance-agence.sh create
```

Toutes les actions acceptent `--dry-run` avant la sous-commande. Les chemins peuvent être remplacés par `AGENCY_DATA_DIR`, `AGENCY_BACKUP_DIR`, `AGENCY_ENV_FILE` et `AGENCY_COMPOSE_FILE`. La configuration OpenStack (`OS_*`) reste hors du dépôt et n'est pas consommée par le script actuel.

## Exploitation

- **Créer / mettre à jour** : `create` démarre la pile ; `update` tire les images configurées et recrée les conteneurs. Avant une mise à jour, faire une sauvegarde, vérifier la compatibilité des migrations et appliquer les mises à jour de sécurité de l'hôte et du proxy.
- **Superviser** : `status` affiche `docker compose ps`. Ajouter des sondes et alertes de disponibilité, capacité disque, sauvegarde et sécurité au système de supervision de l'hôte avant ouverture à l'agence ; ce dépôt ne configure pas de fournisseur de supervision.
- **Sauvegarder** : `backup` écrit un dump SQL gzip dans `AGENCY_BACKUP_DIR` (par défaut sous le répertoire de l'agence) avec permissions restreintes. Copier ensuite le fichier vers le stockage chiffré séparé et vérifier son intégrité. Le script n'automatise pas la copie hors site.
- **Restaurer** : démarrer une instance cible vide, puis exécuter `restore chemin.sql.gz` avec `CONFIRM_RESTORE` égal à `AGENCY_ID`. La restauration remplace les données de la base cible ; effectuer d'abord un essai sur une instance isolée et vérifier migrations, comptages et accès.
- **Purger les sauvegardes** : `purge` enlève seulement les dumps SQL locaux plus anciens que `BACKUP_RETENTION_DAYS` (365 par défaut). Appliquer la même échéance aux copies hors site.
- **Purger les données applicatives (DC-12)** : le script ne peut pas encore purger les lignes et bundles, car le schéma des prospects, comptes suivis, passages et preuves n'est pas défini dans le code déployable. L'application doit supprimer les prospects à 12 mois sans conversion, garder les bundles jusqu'à la fin du suivi puis 12 mois, et ne conserver que les captures/DOM complets des deux derniers passages, en réduisant les précédents à preuves hachées et verdicts. Ne pas considérer le cron de purge comme opérationnel avant implémentation et vérification de cette purge en base et dans les bundles.
- **Révoquer** : `revoke` arrête l'API et PostgreSQL sans supprimer les données, préserve les preuves pour export/rétention, puis révoquer les accès de l'agence au proxy, comptes opérateur, clés BYOK/connecteurs et accès au projet OVH dans leurs systèmes respectifs. Après confirmation de fin de conservation/export, `destroy` supprime conteneurs, réseau et volume PostgreSQL ; cette commande détruit la base locale.

## Vérifications avant production

Le test ciblé s'exécute sans Cargo : `sh deploy/tests/test-instance-agence.sh`. `shellcheck deploy/instance-agence.sh deploy/tests/test-instance-agence.sh` vérifie les scripts si ShellCheck est installé. Ne lancer `destroy` que pour l'identifiant vérifié ; le test n'appelle jamais Docker en mode dry-run.

Les critères nécessitant un vrai compte, à faire vérifier par un humain :

1. Création et destruction complètes du projet/réseau/instance OVH UE en moins de 30 minutes, avec droits et quotas du compte.
2. Sauvegarde distante restaurée sur une instance de test, puis validation de l'API et de l'intégrité des données.
3. Tentative d'accès croisé entre deux agences démontrant qu'aucune donnée n'est lisible depuis l'autre (projets, réseaux, volumes, proxy et API).
4. Région UE, règles réseau, chiffrement, sauvegarde, supervision, mises à jour et révocation effectivement configurés sur le compte.
5. Purge DC-12 testée en base et dans les bundles après que le schéma et le traitement applicatif existent.
