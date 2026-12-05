# Andando — Référentiel Maître d'Architecture, de Sécurité & Feuille de Route Multi-Phases

Ce document constitue la référence d'ingénierie centrale du projet **Andando**. Il formalise les décisions architecturales, les frontières **Clean Architecture**, le protocole de guidage **DeepSeek / Gemini / Ollama**, la structure des **Skills dynamiques compatibles ECC**, la politique de sécurité **Vert / Orange / Rouge** et le découpage des **Phases 1, 2 et 3**.

---

## 1. Principes Directeurs Non Négociables

1. **Clean Architecture & Inversion de Dépendance** :
   - `andando-core` ne dépend d'aucune base de données, d'aucun client HTTP ni d'aucun framework Web. Toutes les infrastructures (`andando-db`, `andando-llm`, `andando-notifier`, `andando-api`) implémentent les traits définis par le domaine.
2. **Immutabilité & Sûreté Rust** :
   - `unsafe_code = "forbid"` et `clippy::unwrap_used = "deny"` sur l'ensemble du workspace.
   - Création de nouvelles instances lors des transitions d'état (par ex. `ApprovalRequest::approve(...) -> Result<ApprovalRequest, CoreError>`).
3. **Sécurité par Conception (`Security-First`)** :
   - Aucun secret en clair sur disque : chiffrement systématique `AES-256-GCM` avec nonce aléatoire unique de 96 bits dans `andando-db`.
   - Aucun secret retourné en clair par l'API REST : seules des empreintes masquées (`sk-****a9f2`) sont exposées à l'interface.
   - Authentification des appareils mobiles et distants par appairage QR à code éphémère (TTL 5 minutes) échangé contre un JWT signé révocable individuellement.
4. **Qualité & TDD (`80%+` sur les règles métier)** :
   - Tests unitaires isolés par crate + tests d'intégration HTTP/BDD sur les flux critiques.

---

## 2. Architecture Hybride : Desktop + Téléphone + VPS 24/7

```mermaid
flowchart LR
    subgraph SharedUI["Package @andando/ui (React 19 + TS + Tailwind)"]
        Views["Cockpit, Studio Agents, Approvals, Crons, Skills, Vault/QR"]
    end

    SharedUI --> Tauri["apps/andando-desktop (Tauri v2)"]
    SharedUI --> PWA["apps/andando-web (PWA Mobile)"]

    Tauri -->|"Mode Local (127.0.0.1:4747)"| LocalAPI["andando-api embarqué"]
    Tauri -.->|"Bascule 1-clic Mode VPS"| VpsAPI["andando-daemon sur VPS (24/7)"]
    PWA -->|"JWT Appairé par QR Code"| VpsAPI
```

### Pourquoi cette topologie hybride ?
- **En développement quotidien sur PC** : Tauri démarre le moteur Rust localement, accède instantanément à vos dépôts locaux et interroge **Ollama** sans latence réseau ni coût API.
- **En autonomie 24h/24 sur VPS** : `andando-daemon` tourne avec ~20 Mo de RAM, exécute vos Crons nocturnes (veille d'actualités, scan de sites clients à refondre, surveillance d'offres), envoie vos rapports par **Email HTML**, et met en file d'attente sur votre **téléphone** les actions nécessitant votre accord.

---

## 3. Orchestration Multi-LLM & Protocole de Guidage DeepSeek / Gemini / Ollama

### Matrice de Routage Intelligent

| Rôle / Scénario | Modèle Cible | Température | Garde-fous & Raison du Choix |
| :--- | :--- | :---: | :--- |
| **Architecture & Planification complexe** | `deepseek-reasoner` (R1) | `0.2` | Décomposition Clean Architecture, contrats d'interfaces, détection de cas limites avant écriture de code. |
| **Génération de Code & Refactoring** (Laravel, NestJS, AdonisJS, Spring Boot, Rust) | `deepseek-chat` (V3) | `0.1` | Injection ciblée des `SKILL.md` du framework + `JsonSchemaGuardrail` avec validation `serde` et jusqu'à 3 boucles d'auto-correction. |
| **Rédaction Éditoriale** (Articles Tech, Posts LinkedIn, Approche Prospects) | `deepseek-chat` (V3) | `0.6` | Respect du profil de voix éditoriale (`brand-voice`), structure anti-clichés IA, formatage prêt à publier. |
| **Grands Contextes (> 48k tokens) & Fallback** | `gemini-2.5-pro` / `gemini-2.5-flash` | `0.2` | Analyse complète de dépôts GitHub, synthèse multi-articles ou relais automatique (*Circuit Breaker*) si DeepSeek renvoie `429`/`5xx`. |
| **Tri Rapide, Embeddings RAG & Hors-ligne** | `ollama` (`qwen2.5-coder`, `nomic-embed-text`) | `0.1` | Coût `0,00 $` pour filtrer des dizaines d'éléments RSS/offres et vectoriser la mémoire locale. |

### Fonctionnement du `JsonSchemaGuardrail` pour DeepSeek
1. Injection dans le prompt système du contrat JSON attendu et interdiction explicite de texte parasite hors structure lorsqu'un outil ou livrable typé est requis.
2. Extraction déterministe Rust (suppression des balises ` ```json ` éventuelles, détection des délimiteurs `{...}` équilibrés).
3. Désérialisation typée via `serde_json`.
4. Si la validation échoue : construction automatique d'un message correctif contenant l'erreur exacte de parsing (`line/column/missing field`) pour obtenir une sortie conforme sans intervention humaine.

---

## 4. Système Dynamique d'Agents & Skills (Modèle ECC)

Inspiré d'*Everything Claude Code (ECC)*, Andando sépare le moteur d'exécution Rust de l'expertise métier stockée sous forme de fichiers Markdown versionnés et éditables à chaud :

### Catalogue Initial de `skills/`
1. `clean-architecture` — Frontières Domaine / Application / Infrastructure, entités immuables, inversion de dépendance.
2. `clean-code-tdd` — Fonctions courtes, nommage expressif, cycle `RED -> GREEN -> REFACTOR`, couverture >= 80 %.
3. `security-review` — OWASP Top 10, validation d'entrées, requêtes paramétrées, protection des secrets, revue avant commit.
4. `laravel-clean-arch` — Actions/UseCases, FormRequests, DTOs immuables, Eloquent isolé derrière Repositories, Pest/PHPUnit.
5. `nestjs-patterns` — Architecture modulaire hexagonale, DTO `class-validator` / `zod`, Guards, Interceptors, tests e2e.
6. `adonisjs-patterns` — AdonisJS v6, VineJS validation, injection IoC container, Lucid isolé, Japa tests.
7. `springboot-enterprise` — Java 21+ records immuables, Spring Security, validation Jakarta, JPA anti-N+1, JUnit 5 + Testcontainers.
8. `rust-axum-clean` — Handlers minces, extracteurs typés, `thiserror`, états partagés `Arc`, tests `tower::ServiceExt`.
9. `content-linkedin-writer` — Veille d'actualités vers articles de fond et posts LinkedIn engageants sans tournures artificielles.
10. `website-redesign-auditor` — Grille d'audit technique et commercial d'un site d'entreprise (performance, mobile, HTTPS, SEO, UX) et rédaction d'argumentaires de refonte.
11. `vps-ssh-devops-guard` — Diagnostic Linux/Docker/Nginx/Systemd non destructif et règles strictes de sécurité serveur.

### Pipeline Qualité Multi-Agents
Pour toute tâche d'ingénierie logicielle :
1. **`architect`** (avec `clean-architecture`) découpe la solution et définit les contrats.
2. **`fullstack-coder`** (avec le `SKILL.md` du framework cible + `clean-code-tdd`) produit les tests et l'implémentation.
3. **`security-code-reviewer`** (avec `security-review`) vérifie l'absence de failles, de mutations d'état et de dette technique.

---

## 5. Politique d'Autonomie à 3 Niveaux (`Vert / Orange / Rouge`)

| Niveau | Couleur | Exemples d'Actions | Comportement du Moteur |
| :--- | :---: | :--- | :--- |
| `GreenAuto` | **Vert** | Veille News/RSS, scan HTTP/SEO de sites publics, veille d'offres, diagnostic SSH lecture seule (`df -h`, `docker ps`), brouillons d'articles, envoi de **rapports Email** à vous-même. | Exécuté à 100 % automatiquement par le `Scheduler` et journalisé. |
| `OrangeApproval` | **Orange** | Publication LinkedIn, envoi d'email de prospection à un client, soumission de candidature, création de PR GitHub, `docker compose restart` sur VPS. | Préparé à 100 % par l'agent, puis mis en pause dans `approval_queue` jusqu'à votre **clic « Approuver »** sur Desktop ou Mobile. |
| `RedRestricted` | **Rouge** | Commandes SSH modifiant le pare-feu/système, suppression de fichiers ou de tables BDD, suppression de branches/repos, rotation de secrets. | Bloqué en Cron automatique ; exige une **double confirmation explicite** avec motif dans l'UI authentifiée. |

---

## 6. Détail des Phases d'Évolution

### Phase 1 — Socle Fondateur Hybride (Livrée en `<= 20` commits)
- Workspace Cargo + pnpm, domaine `andando-core`, coffre-fort `AES-256-GCM` & SQLite (`andando-db`).
- Routeur `DeepSeek` + `Gemini` + `Ollama`, `JsonSchemaGuardrail` et `CostGuard` (`andando-llm`).
- Registre dynamique `SKILL.md` & `AGENT.md` avec les 11 skills pré-intégrés (`andando-skills`).
- Planificateur Cron & File d'approbation Vert/Orange/Rouge (`andando-scheduler`) + Rapports Email HTML (`andando-notifier`).
- API `Axum` REST + WebSocket + Appairage Mobile QR Code JWT (`andando-api`), `andando-daemon` & `andando-cli`.
- Package partagé `@andando/ui`, Mobile PWA (`andando-web`), Desktop `Tauri v2` (`andando-desktop`) et CI GitHub Actions.

### Phase 2 — Ingénierie Multi-Frameworks & DevOps (Livrée)
- **`crates/andando-coder`** : Pipeline Clean Architecture en 3 étapes (*Architect Blueprint → Fullstack TDD Coder → Adversarial Security Reviewer* avec passe d'auto-correction automatique si le Reviewer détecte une anomalie critique) + `WorkspaceVerifier` sandboxé sans interpolation shell pour **Laravel, NestJS, AdonisJS v6, Spring Boot et Rust Axum**.
- **`crates/andando-devops`** : Opérateur SSHv2 pur Rust (`russh` + `ring`, zéro dépendance C OpenSSL) déchiffrant les clés en mémoire vive avec playbooks de diagnostic `GreenAuto` et interception des commandes chaînées/destructrices vers la file d'approbation, plus connecteur GitHub REST v3 (dashboard repo, CI Actions, propositions de Pull Requests soumises à validation 1-clic).
- **Documentation Open Source & `rustdoc`** : Documentation complète au niveau crates/modules/traits avec doc-tests exécutables (`cargo test --doc`), `CONTRIBUTING.md`, `SECURITY.md` et vérification stricte `RUSTDOCFLAGS="-D warnings"` dans GitHub Actions CI.

### Phase 3 — Croissance Commerciale, Veille Carrière & Studio Éditorial (Livrée)
- **`crates/andando-growth`** :
  - **Scanner Parallèle de Sites Clients (`WebsiteRedesignAuditor`)** : analyse concurrente protégée contre le SSRF (`validate_public_http_url` bloquant les réseaux privés/loopback en production), extraction déterministe des signaux HTML/SEO/Mobile/HTTPS/TTFB, calcul d'un *Score d'Opportunité de Refonte (`/100`)*, rédaction d'emails d'approche consultatifs mis en file `OrangeApproval` et envoi de tableaux de synthèse par Email HTML.
  - **Veille Offres & Missions (`CareerOpportunityMatcher`)** : parseur RSS 2.0 / Atom rapide, scoring d'affinité avec votre stack polyglotte (*Laravel, NestJS, AdonisJS, Spring Boot, Rust, Clean Architecture*) et préparation des candidatures sur mesure en file d'approbation 1-clic.
- **`crates/andando-content`** :
  - **Studio News → Blog & LinkedIn (`NewsToEditorialStudio`)** : agrégation de flux Tech/IA, synthèse JSON encadrée générant un article de blog Markdown écrit sur disque (`./generated-content/articles/YYYY-MM-DD-slug.md`) et un post LinkedIn mis en file `OrangeApproval`.
  - **Connecteur LinkedIn UGC (`LinkedInPublisher`)** : publication officielle sur `/v2/ugcPosts` strictement conditionnée à `ApprovalStatus::Approved` avec jetons chiffrés dans le coffre-fort `AES-256-GCM`.

### Phase 4 — Mémoire Long-Terme RAG, Streaming Temps Réel & Release `v1.0.0` (Livrée)
- **`crates/andando-memory` (Second Brain RAG)** : moteur hybride combinant scoring lexical BM25 (`0.65`) et similarité cosinus vectorielle L2-normalisée (`0.35`) sur SQLite (`ProfileCv`, `BrandVoice`, `ArchitectureDecision`, `ProspectLedger`, `DocumentChunk`), avec embeddings locaux Ollama (`nomic-embed-text`) et repli déterministe 128-d sans dépendance cloud.
- **Injection Automatique RAG & Contexte Dépôt Local** : enrichissement transparent des prompts `execute_chat` avec les souvenirs pertinents du Second Brain et l'inspection des manifestes (`Cargo.toml`, `package.json`, `composer.json`, `pom.xml`) du workspace ciblé.
- **Streaming WebSocket Token-par-Token (`AgentTokenDelta`)** : diffusion temps réel sur `/api/v1/ws` des tokens et du raisonnement DeepSeek R1/V3 directement dans `AgentStudioView`.
- **Auto-Dispatch 1-Clic (`auto_execute`)** : l'action **Approve & Execute** déclenche automatiquement l'ouverture de la PR GitHub, la publication LinkedIn `/v2/ugcPosts` ou la commande SSH validée et consigne le reçu d'exécution.
- **Pipeline Release Multi-OS (`v1.0.0`)** : vue `Memory & RAG` dans `@andando/ui`, `CHANGELOG.md` et `.github/workflows/release.yml` (binaires Linux VPS & Windows).

---

## 7. Déploiement 24/7 sur VPS (Docker + HTTPS / Tailscale)

Le kit de production fourni à la racine (`Dockerfile`, `docker-compose.yml`, `deploy/Caddyfile`) permet de déployer le démon en quelques secondes avec une empreinte RAM minimale :

```bash
cp .env.example .env
# Renseignez ANDANDO_MASTER_KEY et ANDANDO_JWT_SECRET avec des secrets forts (openssl rand -hex 32)
docker compose up -d --build
```

Une fois en ligne derrière Caddy (HTTPS automatique) ou Tailscale :
1. Générez un code d'appairage à usage unique (`andando pair` ou onglet **Vault & QR**).
2. Connectez votre **PWA Mobile** ou basculez votre **App Desktop Tauri v2** sur `24/7 VPS`.
