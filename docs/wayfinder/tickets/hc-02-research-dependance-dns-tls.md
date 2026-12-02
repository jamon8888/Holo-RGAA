# Quelle dépendance pour le collecteur Domaine (DNS TXT/MX, certificat TLS) ?

- Label: `wayfinder:research` (AFK)
- Status: open · Assignee: (unclaimed)
- Blocks: F-MES-2, F-AUD-2 (délivrabilité), F-AUD-3 (sécurité passive)
- Blocked by: (none — frontier)

## Question

Le workspace n'a aucune dépendance de résolution DNS directe (le crawler résout via `spider`, `rgaa-spider/src/egress.rs`). Quelle crate retenir pour lire SPF, `_dmarc`, MX, et pour lire le certificat TLS d'un hôte (émetteur, expiration) ? Critères : licence compatible, maintenance, pile TLS déjà présente dans `Cargo.lock`, taille ajoutée au binaire, possibilité de réutiliser la garde anti-adresses privées.

## Context

Lire `Cargo.lock` pour connaître la pile TLS et DNS déjà tirée transitivement avant de proposer quoi que ce soit. Sources primaires (docs.rs, dépôts). Écrire dans `research/hc-02-dependance-dns-tls.md` avec une recommandation et l'alternative écartée.

## Answer (to record on resolution)

Resolution comment + context pointer in the map's Decisions-so-far.
