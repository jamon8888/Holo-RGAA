# Dépendance du collecteur Domaine : DNS TXT/MX et certificat TLS

Recherche du 2026-12-02. Ticket : `tickets/hc-02-research-dependance-dns-tls.md`. Besoin : F-MES-2 du PRD
`docs/strategy/PRD-holo-compte-agences-esn.md` (SPF, DMARC, MX, certificat TLS : émetteur, expiration ; garde
anti-adresses privées).

## Limite de méthode

Faits relevés dans `rgaa-rs/Cargo.lock`, les `Cargo.toml`, les sources des crates téléchargées dans le registre
cargo local (code publié, lu ligne à ligne) et l'API crates.io (versions, dates, licences). Un prototype jetable
(hors dépôt, dans le scratchpad de session) a été compilé et exécuté contre `example.com` et
`expired.badssl.com`. Le binaire du workspace n'a pas été recompilé avec les nouvelles dépendances : l'impact sur
le `Cargo.lock` réel est déduit par différence entre le lock du prototype et celui du workspace.

## 1. État du lock (existant)

**Licence du workspace** : pas de fichier `LICENSE` à la racine ni dans `rgaa-rs/` ; les 32 crates déclarent
`license = "MIT"`. Pas de `deny.toml` (aucune liste de licences autorisées outillée).

**Pile TLS** : les deux piles sont déjà tirées.

| Crate | Version | Origine |
|---|---|---|
| `rustls` | 0.23.46 | reqwest 0.12 (`rustls-tls`, crates internes), reqwest 0.13, sqlx, tokio-tungstenite |
| `rustls` features crypto | `ring` **et** `aws-lc-rs` | les deux fournisseurs sont activés (ring 0.17.14, aws-lc-rs 1.19.0) |
| `tokio-rustls` | 0.26.6 | reqwest |
| `rustls-webpki` / `webpki-roots` | 0.103.17 / 1.0.12 (et 0.26.11) | rustls, tokio-tungstenite |
| `rustls-platform-verifier` | 0.7.1 | reqwest 0.13 (feature `rustls`) |
| `native-tls` / `openssl` | 0.2.18 / 0.10.82 | hf-hub (fastembed), reqwest 0.12 par défaut côté crates qui n'ont pas coupé `default-features` |

**reqwest en deux versions** : 0.12.28 (dépendance directe des crates internes) et **0.13.5**, tiré par `spider`
2.54.2 et `rig-core` 0.42. `spider::client` réexporte `reqwest` 0.13 (`pub use reqwest::{dns, ...}` dans
`spider-2.54.2/src/client.rs`). Conséquence : `PublicResolver` implémente le trait `Resolve` de **reqwest 0.13**,
pas celui de 0.12.

**DNS** : aucune crate de résolution DNS dans le lock (ni `hickory-*`, ni `trust-dns-*`, ni `domain`). Le crawler
et `rgaa-api` résolvent via `tokio::net::lookup_host` (getaddrinfo du système), qui ne sait faire que A/AAAA.
TXT et MX exigent donc une nouvelle dépendance.

**X.509** : aucun parseur de certificat (`x509-parser`, `x509-cert`, `asn1-rs`, `der-parser` absents). En revanche
`der` 0.8.3 et `const-oid` 0.10.3 (RustCrypto) sont déjà là (via ureq ← hf-hub ← fastembed), ce qui réduit le coût
de `x509-cert` 0.3.

**Toolchain** : `rust-toolchain.toml` épingle 1.98.1 ; `rust-version = "1.80"` du workspace est déjà dépassé de
fait (lancedb exige edition2024). Les MSRV des candidats (1.87, 1.88) ne posent pas de problème réel.

## 2. La garde existante (`rgaa-rs/crates/rgaa-spider/src/egress.rs`)

- `forbidden_domain(host)` (pub) : refuse vide, `localhost`, `*.localhost`, `*.local`, `*.internal`,
  `metadata`, `metadata.*`.
- `is_forbidden_ip(ip)` (pub) : refuse privé, boucle locale, lien local, non spécifié, multicast, broadcast,
  100.64/10, 198.18/15, 192.0.0/24, 192.0.2/24, 240/4 ; en IPv6 ULA, lien local, et les IPv4 encapsulées
  (`::ffff:`, 6to4 `2002::/16`, NAT64 `64:ff9b::/96`).
- `PublicResolver` (**pub(crate)**) : implémente `spider::client::dns::Resolve` ; refuse le nom interdit, résout
  par `lookup_host`, et **échoue toute la réponse** si une seule adresse est interdite. Les adresses rendues sont
  celles auxquelles reqwest se connecte, ce qui ferme le rebinding DNS entre contrôle et connexion.
- `public_http_url(raw)` (pub(crate)) : schéma http(s), pas d'identifiants, hôte IP littéral ou nom vérifié.
- `forbidden_domain` et `is_forbidden_ip` sont réexportés par `rgaa-spider/src/lib.rs` et réutilisés par
  `rgaa-api/src/routes.rs` (contrôle de l'URL soumise, avec un second `lookup_host`).

**Point d'attention vérifié** : un hôte IP littéral ne passe pas par le résolveur (`hyper-util` 0.1.21,
`connect/http.rs:559`, `SocketAddrs::try_parse` avant tout appel au résolveur). `PublicResolver` seul ne protège
donc pas une URL `https://10.0.0.1/` : il faut `public_http_url` en amont, comme le fait `spider_tool.rs`.

## 3. Comparatif

### DNS (TXT, MX)

| Critère | **hickory-resolver 0.26.4** | domain 0.13.1 (NLnet Labs) | simple-dns 0.13.1 | mail-auth 0.16.1 (Stalwart) |
|---|---|---|---|---|
| Licence | MIT OR Apache-2.0 | BSD-3-Clause | MIT | Apache-2.0 OR MIT |
| Dernière release | 2026-11-24 ; 0.26.0 le 2026-04-16, 4 correctifs depuis | 2026-11-27 ; 0.12 → 0.13 en 2026 | 2026-11-16 | 2026-11-28 |
| Ce qu'elle fait | résolveur stub complet (UDP+TCP, troncature, cache, pool de serveurs) ; `txt_lookup`, `mx_lookup` | bibliothèque DNS large (protocole, résolveur stub, zones, DNSSEC) | **codec de paquets seul**, pas de transport | analyse et évaluation SPF/DKIM/DMARC/ARC, résolution via hickory |
| Déjà dans le lock | non | non | non | non |
| Async tokio | oui (feature `tokio`) | oui | sans objet | oui |
| Taille | crates 165 Ko + 315 Ko (proto) + hickory-net | crate de 1 Mo | 65 Ko | tire hickory + mail-parser + crypto (aws-lc-rs, rsa…) |

### Certificat TLS (émetteur, expiration, SAN)

| Critère | **x509-cert 0.3.1 (RustCrypto)** | x509-parser 0.18.1 (rusticata) |
|---|---|---|
| Licence | Apache-2.0 OR MIT | MIT OR Apache-2.0 |
| Dernière release | 2026-11-20 (dépôt `RustCrypto/formats` actif, push du 2026-11-29) | 2026-02-05 (rythme annuel) |
| Dépendances | `der` 0.8 et `const-oid` 0.10 **déjà dans le lock** ; ajoute `spki`, `der_derive`, `flagset` | ajoute `asn1-rs`, `der-parser`, `oid-registry`, `rusticata-macros` (nom 7 et time déjà présents) |
| API vérifiée | `Certificate::from_der`, `tbs_certificate().issuer() / subject() / validity()`, `get_extension::<SubjectAltName>()` | non prototypée |

**Récupération du certificat** : `reqwest` sait déjà la rendre. `ClientBuilder::tls_info(true)` ajoute à la
réponse une extension `reqwest::tls::TlsInfo` dont `peer_certificate()` rend le **certificat feuille en DER**
(côté rustls, `connect.rs` prend `peer_certificates().first()`). La feuille suffit au besoin : émetteur, sujet,
dates et SAN y sont. La chaîne intermédiaire n'est pas exposée par reqwest ; si un auditeur en a besoin plus tard,
`tokio-rustls` (déjà présent) donne `peer_certificates()` complet sur une connexion TCP ouverte à la main.

**Lire un certificat invalide** : un vérificateur standard fait échouer la poignée de main sur un certificat
expiré, or c'est précisément ce qu'on veut constater. Solution prototypée : un `ServerCertVerifier` qui délègue à
`WebPkiServerVerifier` (racines `webpki-roots`, déterministes, plutôt que le magasin du système), **consigne le
verdict** puis rend `ServerCertVerified::assertion()`, tout en déléguant réellement `verify_tls12_signature` /
`verify_tls13_signature`. On le passe à reqwest 0.13 par `tls_backend_preconfigured(rustls::ClientConfig)`.
Acceptable ici parce que la requête est un `HEAD` sans cookie ni secret. Résultat sur `expired.badssl.com` :
`InvalidCertificate(Expired…)` consigné, émetteur COMODO, validité 2015-04-09 → 2015-04-12, SAN lus.

**Piège vérifié** : `rustls` a `ring` et `aws-lc-rs` activés ensemble dans le lock ; `ClientConfig::builder()`
panique alors (`CryptoProvider::get_default_or_install_from_crate_features`, `crypto/mod.rs:243`). Il faut
`ClientConfig::builder_with_provider(Arc::new(rustls::crypto::aws_lc_rs::default_provider()))` (aws-lc-rs est le
fournisseur de reqwest 0.13).

### Coût mesuré (prototype)

Crates **nouvelles** par rapport au lock du workspace : `hickory-resolver`, `hickory-proto`, `hickory-net`,
`prefix-trie`, `critical-section`, `array-const-fn-init` (côté DNS) ; `x509-cert`, `spki`, `der_derive`,
`flagset` (côté X.509). Toutes MIT et/ou Apache-2.0 (`flagset` : Apache-2.0 seul, compatible avec une
distribution MIT, avis à conserver). Binaire release strippé du prototype : 7,66 Mo avec hickory contre 6,25 Mo
sans, soit **environ +1,4 Mo** pour hickory dans un binaire qui contient déjà reqwest + rustls.

## 4. Recommandation

1. **DNS : `hickory-resolver` 0.26**, `default-features = false, features = ["tokio"]`. Sans `system-config`, il
   ne lit pas `/etc/resolv.conf` : on lui donne un `ResolverConfig` explicite
   (`ResolverConfig::udp_and_tcp(&CLOUDFLARE)` ou `QUAD9`, surchargeable par configuration d'exploitation) via
   `Resolver::builder_with_config(config, TokioRuntimeProvider::default()).build()`. Le résolveur utilisé est
   consigné dans le bundle (R4) : la preuve dit d'où vient la réponse.
2. **Certificat : pas de nouvelle pile TLS.** reqwest 0.13 (déjà tiré par spider) + `rustls` 0.23 (déjà là) avec
   le vérificateur qui consigne, `tls_info(true)`, et le `PublicResolver` existant. La même requête `HEAD` fournit
   les en-têtes HTTP également demandés par F-MES-2.
3. **Parseur : `x509-cert` 0.3**, `default-features = false, features = ["std"]` (réutilise `der` 0.8.3 déjà
   présent).
4. **Pas de parseur SPF/DMARC tiers** : le collecteur stocke les chaînes TXT brutes (concaténation des segments
   d'un même enregistrement) ; filtrer `v=spf1` / `v=DMARC1` et découper les balises relève de l'auditeur F-AUD-2.

Prototype validé : `example.com` rend SPF `v=spf1 -all`, DMARC `v=DMARC1;p=reject;…`, MX `0 .` (null MX),
certificat émis par « Cloudflare TLS Issuing ECC CA 3 », verdict webpki `Ok`.

## 5. Alternatives écartées

- **mail-auth** : fait l'évaluation SPF/DMARC complète, mais tire hickory **plus** mail-parser et une pile crypto
  (aws-lc-sys, rsa, ed25519) pour un besoin qui se limite à lire des TXT. À reconsidérer seulement si F-AUD-2 doit
  évaluer SPF (résolution récursive des `include:`), pas seulement le constater.
- **domain** (NLnet Labs) : solide mais une seule crate de 1 Mo de source (contre 165 Ko + 315 Ko pour hickory-resolver + proto), API plus bas niveau, ruptures à chaque
  version mineure, licence BSD-3 (compatible mais une licence de plus).
- **simple-dns** : codec seul ; il faudrait écrire transport UDP, repli TCP sur troncature, délais et relances.
- **x509-parser** : correct, mais quatre crates nouvelles au lieu de réutiliser `der` déjà présent, et release
  moins fréquente.
- **reqwest 0.12 au lieu de 0.13** : possible pour `tls_info`, mais `PublicResolver` implémente le trait de
  0.13 ; il faudrait dupliquer la garde.
- **`tokio-rustls` à la main** : donne la chaîne complète mais oblige à réécrire connexion, SNI et résolution
  gardée ; inutile tant que la feuille suffit.

## 6. Esquisse : la garde appliquée au collecteur

```rust
// Collecteur dans rgaa-spider (ou PublicResolver/public_http_url passés en `pub`).
pub async fn collect_domain(domain: &str) -> Result<DomainEvidence, CollectError> {
    // 1. Nom : refuser localhost, *.internal, metadata… avant toute requête DNS.
    //    Évite de sonder une zone interne en split-horizon.
    if forbidden_domain(domain) { return Err(CollectError::Forbidden) }

    // 2. DNS TXT/MX : résolveur public explicite, jamais celui de la machine.
    //    Les MX rendus sont consignés, jamais contactés par ce collecteur.
    let dns = Resolver::builder_with_config(ResolverConfig::udp_and_tcp(&QUAD9),
                                            TokioRuntimeProvider::default()).build()?;
    let spf   = dns.txt_lookup(format!("{domain}.")).await;
    let dmarc = dns.txt_lookup(format!("_dmarc.{domain}.")).await;
    let mx    = dns.mx_lookup(format!("{domain}.")).await;

    // 3. TLS + en-têtes : l'URL passe par public_http_url (les IP littérales contournent
    //    le résolveur), puis la connexion passe par PublicResolver (anti-rebinding).
    let url = format!("https://{domain}/");
    if !public_http_url(&url) { return Err(CollectError::Forbidden) }
    let client = reqwest::Client::builder()          // reqwest 0.13 = spider::client
        .dns_resolver(Arc::new(PublicResolver))
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none()) // sinon re-contrôler chaque saut
        .tls_backend_preconfigured(recording_tls_config()) // vérificateur qui consigne
        .tls_info(true)
        .build()?;
    let resp = client.head(&url).send().await?;
    // TlsInfo::peer_certificate() -> x509_cert::Certificate::from_der -> émetteur, dates, SAN.
    // Chaque réponse brute (TXT, MX, DER, en-têtes) est hachée et versée au bundle (F-MES-3).
    todo!()
}
```

Notes : un client (donc un vérificateur) par collecte, car le verdict consigné est un état partagé par connexion ;
`PublicResolver` passe de `pub(crate)` à `pub` ou le collecteur vit dans `rgaa-spider`. Si les redirections doivent
être suivies, une `Policy::custom` appelle `public_http_url` sur chaque saut.

## 7. Incertitudes

- Délais et relances de hickory (`ResolverOpts`) non réglés ni mesurés ; sortie UDP/TCP 53 vers un résolveur
  public non vérifiée dans le déploiement cible (VPS, poste client desktop de hc-03).
- Le lock réel du workspace n'a pas été modifié : versions effectivement résolues à confirmer au premier
  `cargo add` (le prototype a pris rustls 0.23.47, hyper 1.13.0, simple montée de correctif).
- Gain de taille de `x509-cert` seul non isolé.
- Absence de `deny.toml` : la compatibilité de licence n'est pas contrôlée en CI.

## Sources

- `rgaa-rs/Cargo.lock`, `rgaa-rs/Cargo.toml`, `rgaa-rs/crates/*/Cargo.toml`, `rgaa-rs/rust-toolchain.toml`.
- `rgaa-rs/crates/rgaa-spider/src/egress.rs`, `spider_tool.rs`, `lib.rs` ; `rgaa-rs/crates/rgaa-api/src/routes.rs`.
- Sources publiées (registre cargo) : `spider-2.54.2/src/client.rs` ; `reqwest-0.13.5/src/async_impl/client.rs`
  (`tls_info`, `tls_backend_preconfigured`, `dns_resolver`), `src/tls.rs` (`TlsInfo::peer_certificate`),
  `Cargo.toml` (feature `rustls` = aws-lc-rs + platform-verifier) ; `reqwest-0.12.28/src/connect.rs` ;
  `rustls-0.23.46/src/crypto/mod.rs`, `src/common_state.rs` (`peer_certificates`) ;
  `hyper-util-0.1.21/src/client/legacy/connect/http.rs` ; `hickory-resolver-0.26.4/src/resolver.rs`,
  `src/config.rs` ; `hickory-proto-0.26.4/src/rr/rdata/{txt,mx}.rs`.
- crates.io API : <https://crates.io/api/v1/crates/hickory-resolver>, `…/domain`, `…/simple-dns`, `…/mail-auth`,
  `…/x509-cert`, `…/x509-parser` (versions, dates, licences, dépendances, features).
- Dépôts : <https://github.com/hickory-dns/hickory-dns> (dernier push 2026-12-02),
  <https://github.com/RustCrypto/formats> (dernier push 2026-11-29), <https://github.com/rusticata/x509-parser>,
  <https://github.com/nlnetlabs/domain>, <https://github.com/stalwartlabs/mail-auth>.
- Fichiers de licence lus dans les crates publiées : `LICENSE-MIT` / `LICENSE-APACHE` (hickory-*, x509-cert,
  spki, der_derive, prefix-trie, critical-section, array-const-fn-init), `LICENSE` Apache-2.0 (flagset).
