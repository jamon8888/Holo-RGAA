# Quelle dépendance pour le collecteur Domaine (DNS TXT/MX, certificat TLS) ?

- Label: `wayfinder:research` (AFK)
- Status: closed · Assignee: research agent
- Blocks: F-MES-2, F-AUD-2 (délivrabilité), F-AUD-3 (sécurité passive)
- Blocked by: (none — frontier)

## Question

Le workspace n'a aucune dépendance de résolution DNS directe (le crawler résout via `spider`, `rgaa-spider/src/egress.rs`). Quelle crate retenir pour lire SPF, `_dmarc`, MX, et pour lire le certificat TLS d'un hôte (émetteur, expiration) ? Critères : licence compatible, maintenance, pile TLS déjà présente dans `Cargo.lock`, taille ajoutée au binaire, possibilité de réutiliser la garde anti-adresses privées.

## Context

Lire `Cargo.lock` pour connaître la pile TLS et DNS déjà tirée transitivement avant de proposer quoi que ce soit. Sources primaires (docs.rs, dépôts). Écrire dans `research/hc-02-dependance-dns-tls.md` avec une recommandation et l'alternative écartée.

## Answer (to record on resolution)

Resolution comment + context pointer in the map's Decisions-so-far.

## Resolution (closed)

- DNS : `hickory-resolver` 0.26 (MIT OR Apache-2.0, release du 2026-11-24), `default-features = false, features = ["tokio"]`, avec un `ResolverConfig` public explicite (Quad9/Cloudflare, surchargeable) plutôt que `/etc/resolv.conf` ; environ +1,4 Mo au binaire release, 6 crates nouvelles.
- Certificat : aucune nouvelle pile TLS. reqwest 0.13 (déjà tiré par spider) + rustls 0.23 avec un vérificateur qui délègue à webpki et consigne le verdict, `tls_info(true)` pour la feuille DER ; la même requête `HEAD` donne les en-têtes HTTP.
- Parseur : `x509-cert` 0.3 (réutilise `der` 0.8.3 déjà dans le lock) ; émetteur, validité et SAN lus dans le prototype, y compris sur un certificat expiré.
- Garde : `forbidden_domain` avant les requêtes DNS, `public_http_url` puis `PublicResolver` (trait reqwest 0.13) pour la connexion TLS ; les IP littérales contournent le résolveur, d'où le contrôle d'URL en amont.
- Écartés : mail-auth (tire hickory + mail-parser + crypto pour lire des TXT), domain, simple-dns (codec sans transport), x509-parser (4 crates nouvelles). Piège : `rustls` a ring et aws-lc-rs activés, il faut `builder_with_provider`.
- Note complète : `research/hc-02-dependance-dns-tls.md`.
