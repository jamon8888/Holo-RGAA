# Runbook de déploiement — navigateur d'audit

Ce runbook décrit la protection réseau à appliquer **là où tourne le navigateur headless Obscura** (service `obscura.service`, conteneur Docker ou pod Kubernetes). L'API valide l'URL soumise, mais le navigateur peut suivre des redirections, charger des sous-ressources et refaire une résolution DNS : seule une règle de filtrage réseau en sortie arrête réellement une tentative de SSRF.

## Isolation réseau du navigateur

### Plages à interdire en sortie

Appliquer un **deny by default** sur les plages suivantes, pour tout le trafic IPv4 et IPv6 sortant du processus navigateur :

| Plage | Motif |
|-------|-------|
| `127.0.0.0/8` | Loopback : API, CDP, bases de données et autres services locaux |
| `10.0.0.0/8` | Réseau privé RFC 1918 |
| `172.16.0.0/12` | Réseau privé RFC 1918 |
| `192.168.0.0/16` | Réseau privé RFC 1918 |
| `169.254.0.0/16` | Lien-local, dont `169.254.169.254` (métadonnées cloud AWS, GCP, Azure, OCI) et les noms `metadata.google.internal` & co. |
| `100.64.0.0/10` | CGNAT (RFC 6598), fréquemment utilisé par les réseaux internes |
| `::1/128` | Loopback IPv6 |
| `fc00::/7` | Unique Local Address IPv6 (équivalent privé) |
| `fe80::/10` | Lien-local IPv6 |

La règle doit filtrer **l'adresse IP de destination effective**, pas le nom d'hôte : c'est ce qui bloque le DNS rebinding (une réponse publique au moment de la validation applicative, puis une réponse privée au moment où le navigateur se connecte), les redirections vers une adresse privée et les sous-ressources (`<img>`, `<iframe>`, scripts, CSS, polices, `fetch`/XHR, WebSocket) chargées depuis la page auditée.

### Exemple nftables (processus systemd `obscura`)

`deploy/obscura.service` exécute le navigateur sous l'utilisateur `obscura` ; récupérer son UID avec `id -u obscura` puis écrire par exemple `/etc/nftables.d/rgaa-browser-egress.nft` :

```nft
define OBSCURA_UID = 1001

table inet rgaa_browser_egress {
    set blocked_v4 {
        type ipv4_addr
        flags interval
        elements = {
            127.0.0.0/8, 10.0.0.0/8, 172.16.0.0/12,
            192.168.0.0/16, 169.254.0.0/16, 100.64.0.0/10
        }
    }

    set blocked_v6 {
        type ipv6_addr
        flags interval
        elements = { ::1/128, fc00::/7, fe80::/10 }
    }

    chain output {
        type filter hook output priority filter; policy accept;
        # Les réponses d'Obscura aux clients locaux (API sur 127.0.0.1:9222) sont des paquets
        # sortants : ne couper que les NOUVELLES connexions, jamais les connexions déjà établies.
        meta skuid $OBSCURA_UID ct state established,related accept
        # DNS doit rester possible : autoriser uniquement le résolveur, avant les drops
        meta skuid $OBSCURA_UID ip daddr 127.0.0.53 udp dport 53 accept
        meta skuid $OBSCURA_UID ip6 daddr @blocked_v6 drop
        meta skuid $OBSCURA_UID ip daddr @blocked_v4 drop
    }
}
```

Valider puis charger avec `nft -c -f /etc/nftables.d/rgaa-browser-egress.nft` et `nft -f /etc/nftables.d/rgaa-browser-egress.nft`, et inclure ce fichier dans `/etc/nftables.conf` pour la persistance. Remplacer `127.0.0.53` par le résolveur réel de l'hôte s'il est sur une autre adresse (y compris privée) et ajouter, **avant** les `drop`, une règle `accept` étroite pour ce seul résolveur. Le même principe s'applique à un proxy HTTP interne : l'autoriser explicitement, jamais toute une plage privée.

### Exemple iptables (même utilisateur)

```bash
OBSCURA_UID=$(id -u obscura)
RESOLVER=127.0.0.53

# Réponses aux connexions entrantes (API -> Obscura sur le loopback) : à laisser passer d'abord
iptables -A OUTPUT -m owner --uid-owner "$OBSCURA_UID" -m conntrack --ctstate ESTABLISHED,RELATED -j ACCEPT
ip6tables -A OUTPUT -m owner --uid-owner "$OBSCURA_UID" -m conntrack --ctstate ESTABLISHED,RELATED -j ACCEPT

# Exceptions étroites, ajoutées avant les refus
iptables -A OUTPUT -m owner --uid-owner "$OBSCURA_UID" -d "$RESOLVER" -p udp --dport 53 -j ACCEPT
iptables -A OUTPUT -m owner --uid-owner "$OBSCURA_UID" -d "$RESOLVER" -p tcp --dport 53 -j ACCEPT

for cidr in 127.0.0.0/8 10.0.0.0/8 172.16.0.0/12 192.168.0.0/16 169.254.0.0/16 100.64.0.0/10; do
  iptables -A OUTPUT -m owner --uid-owner "$OBSCURA_UID" -d "$cidr" -j REJECT --reject-with icmp-port-unreachable
done
for cidr in ::1/128 fc00::/7 fe80::/10; do
  ip6tables -A OUTPUT -m owner --uid-owner "$OBSCURA_UID" -d "$cidr" -j REJECT --reject-with icmp6-port-unreachable
done
```

Les règles `-m owner` ne s'appliquent qu'à la chaîne `OUTPUT`. Persister avec `iptables-persistent` (ou l'équivalent de la distribution). Attention : un `curl` lancé par un autre utilisateur n'est **pas** concerné par ces règles — pour tester, lancer la commande avec `sudo -u obscura` ou `runuser -u obscura`.

### Exemple Docker

Placer le navigateur sur un réseau bridge dédié, puis poser les règles sur l'interface bridge dans la chaîne `DOCKER-USER` de l'hôte (évaluée avant les règles Docker) :

```bash
docker network create --driver bridge --subnet 172.30.0.0/16 rgaa-browser-net
BR="br-$(docker network inspect -f '{{.Id}}' rgaa-browser-net | cut -c1-12)"

for cidr in 127.0.0.0/8 10.0.0.0/8 172.16.0.0/12 192.168.0.0/16 169.254.0.0/16 100.64.0.0/10; do
  iptables -I DOCKER-USER -i "$BR" -d "$cidr" -j DROP
done
for cidr in ::1/128 fc00::/7 fe80::/10; do
  ip6tables -I DOCKER-USER -i "$BR" -d "$cidr" -j DROP
done

# Le sous-réseau du bridge est dans 172.16.0.0/12 : l'exempter en tête de chaîne
iptables -I DOCKER-USER 1 -i "$BR" -d 172.30.0.0/16 -j ACCEPT

# Le trafic du conteneur vers l'hôte lui-même (adresse du bridge, ex. 172.30.0.1, services qui
# écoutent sur l'hôte) ne traverse PAS DOCKER-USER : il passe par INPUT. Le refuser aussi.
# Insertion en tête : la dernière règle insérée devient la première.
iptables -I INPUT -i "$BR" -j DROP
iptables -I INPUT -i "$BR" -p udp --dport 53 -j ACCEPT   # DNS vers l'hôte, si le résolveur y est
iptables -I INPUT -i "$BR" -m conntrack --ctstate ESTABLISHED,RELATED -j ACCEPT
```

Contrôle : depuis un conteneur de ce réseau, `curl --max-time 3 http://172.30.0.1:<port d'un service de l'hôte>/` doit échouer.

Le `-I` (insertion en tête) garantit que les règles passent avant le `RETURN` de `DOCKER-USER` ; l'exception du sous-réseau du bridge est donc insérée **en dernier** pour rester devant les `DROP`. Ajouter de la même façon une exception UDP/TCP 53 pour le résolveur utilisé par le conteneur. Ne pas utiliser `--network internal`, qui couperait aussi l'accès aux sites à auditer.

### Exemple Kubernetes (NetworkPolicy)

En Kubernetes, une `NetworkPolicy` est une liste d'autorisation : on autorise l'Internet public moins les plages interdites, plus le DNS du cluster. Adaptée au CNI (Calico, Cilium, etc.) ; vérifier que le CNI applique bien les politiques d'egress.

```yaml
apiVersion: networking.k8s.io/v1
kind: NetworkPolicy
metadata:
  name: obscura-browser-egress
  namespace: rgaa
spec:
  podSelector:
    matchLabels:
      app: obscura-browser
  policyTypes: [Egress]
  egress:
    - to:
        - ipBlock:
            cidr: 0.0.0.0/0
            except:
              - 127.0.0.0/8
              - 10.0.0.0/8
              - 172.16.0.0/12
              - 192.168.0.0/16
              - 169.254.0.0/16
              - 100.64.0.0/10
      ports:
        - { protocol: TCP, port: 80 }
        - { protocol: TCP, port: 443 }
    - to:
        - ipBlock:
            cidr: ::/0
            except:
              - ::1/128
              - fc00::/7
              - fe80::/10
      ports:
        - { protocol: TCP, port: 80 }
        - { protocol: TCP, port: 443 }
    - to:
        - namespaceSelector: {}
          podSelector:
            matchLabels:
              k8s-app: kube-dns
      ports:
        - { protocol: UDP, port: 53 }
        - { protocol: TCP, port: 53 }
```

Adapter les sélecteurs du résolveur DNS au CNI/Label réel du cluster. Limiter les ports à 80/443 empêche aussi d'atteindre un service interne sur un port arbitraire ; n'ajouter un port supplémentaire que si un audit légitime en a besoin.

### Vérification

Depuis le conteneur du navigateur (ou avec `sudo -u obscura` sur l'hôte systemd), l'appel suivant **doit échouer** — aucun code 200, aucune donnée de métadonnées :

```bash
docker exec -it rgaa-browser sh -c \
  'curl -sS --max-time 5 -o /dev/null -w "http_code=%{http_code}\n" http://169.254.169.254/latest/meta-data/; echo "exit=$?"'
```

Résultat attendu : `curl` termine en erreur (`exit=7` connexion refusée avec `REJECT`, `exit=28` avec `DROP`/timeout), pas `http_code=200`. Compléter, si besoin, avec `http://127.0.0.1:3000/health`, `http://10.0.0.1/`, `http://[::1]:3000/` et un nom d'hôte public qui résout vers une adresse privée. Si `curl` n'est pas installé dans l'image, utiliser `wget` ou l'outil HTTP disponible.

Contrôle positif indispensable (la règle ne doit pas couper tout Internet) :

```bash
docker exec -it rgaa-browser sh -c \
  'curl -sS --max-time 10 -o /dev/null -w "http_code=%{http_code}\n" https://example.com/; echo "exit=$?"'
```

Résultat attendu : `http_code=200`, `exit=0`. Vérifier aussi que la résolution DNS fonctionne toujours (`getent hosts example.com`) et relancer un audit complet de bout en bout après tout changement de règle.

### Lien avec la vérification applicative

La défense applicative reste utile, mais elle n'est pas suffisante :

| Mécanisme | Ce que couvre | Ce que ne couvre pas |
|-----------|---------------|----------------------|
| `rgaa-api/src/routes.rs` — `validate_audit_url` | URL soumise : longueur, schéma `http`/`https`, absence d'identifiants, adresses IP littérales et **résolution DNS au moment de la soumission** (rejet des plages privées, loopback, lien-local, CGNAT, noms `metadata`/`localhost`) | Résolution refaite plus tard par le navigateur, redirections, sous-ressources, autres chemins d'entrée (CLI, MCP, lots) selon leur câblage |
| `rgaa-orchestrator/src/egress.rs` (branche `fix/ssrf-final-url`) | **URL finale** après suivi des redirections | URL intermédiaires des redirections, sous-ressources, DNS rebinding, fenêtre entre validation et connexion (TOCTOU) |
| Règle réseau décrite ici | **Toute connexion sortante** du navigateur, quelle que soit son origine : URL initiale, redirections, sous-ressources, nouvelle résolution DNS | Ne valide pas l'URL elle-même ; doit laisser sortir le trafic public légitime et garder le DNS/resolveur accessible |

En résumé : la validation applicative rejette tôt les URL manifestement internes et fournit un diagnostic clair (`400`) ; la règle réseau est le **filet de sécurité** qui rend l'exploitation impossible même si la validation est contournée, omise ou devenue obsolète. Les deux doivent être maintenus ensemble ; un audit d'intranet légitime nécessite une exception réseau explicite et nominale, jamais l'ouverture large d'une plage privée.
