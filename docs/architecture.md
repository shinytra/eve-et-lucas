# Architecture

```
crates/couple-core        données et règles métier (sans Tauri ni réseau)
crates/couple-sync        synchro P2P (iroh), appairage, fichiers
apps/desktop/ui           interface web (HTML/CSS/JS, sans étape de build)
apps/desktop/src-tauri    plomberie Tauri : stockage, synchro, rappels, commandes
apps/desktop/e2e          tests de bout en bout via le MCP Tauri
plugins/                  plugins Tauri maison en Kotlin (Android)
```

## Données : un document Automerge par fonctionnalité
Notes, tâches, dates, animés, musiques, galerie, fichiers, lieux, présence… ont chacun leur document [Automerge](https://automerge.org) dont la racine est une table `id -> élément` (identifiants UUID v4). Deux appareils qui n'ont jamais communiqué fusionnent donc sans rien perdre. Une entrée illisible venue d'un autre appareil est ignorée ; un fichier local illisible est mis de côté (`.corrompu-<date>`) sans empêcher le démarrage. Les modifications se font sur une copie, enregistrée sur disque (écriture atomique) avant de remplacer celle en mémoire.

## Synchro (`couple-sync`)
- **Identité** : la clé iroh de l'appareil. La liste des appareils autorisés est elle-même un document synchronisé (`DevicesDoc`) : un appareil appairé avec le PC est appris par les autres.
- **Appairage** (ALPN `eve-et-lucas/pair/1`) : code `EL1:…` à usage unique, valable 10 min.
- **Synchro** (ALPN `eve-et-lucas/sync/1`) : refusée à tout appareil absent de `DevicesDoc`, un flux par document.
- **Fichiers** : liste dans le document `files`, contenu rangé par empreinte BLAKE3 avec `iroh-blobs`. Personne ne peut pousser un contenu, seuls les appareils autorisés peuvent en demander.
- **Réseau** : relais et annuaire publics d'iroh, chiffré de bout en bout.
- **Batterie** : synchro toutes les 60 s au premier plan et tout de suite après une modification ; appareil injoignable réessayé avec un délai croissant ; sur téléphone en arrière-plan, le nœud iroh est mis en pause puis rallumé quand il faut.

## Réveil des appareils (ntfy)
Un document `push` contient une clé AES-256-GCM commune (qui ne voyage que par iroh) et l'adresse ntfy de chaque appareil. Les annonces (arrivées, présences, nouveautés) sont chiffrées avant de passer par ntfy.sh, qui ne voit rien. Sur téléphone, UnifiedPush réveille l'appli fermée ; sur PC, un sujet aléatoire est écouté en continu.

## Android : Kotlin seulement quand il le faut
Tout ce que Rust peut faire est en Rust. Les plugins `plugins/tauri-plugin-*` couvrent le reste : `geofence` (lieux, entrées et sorties), `home-widget` (widgets), `share-target` (menu Partager), `apk-install` (mise à jour). Jamais de code à la main dans `gen/android` (régénéré).

## Interface
Un écran à la fois (`main > section[data-ecran]`) choisi par l'adresse (`#taches`, `#dates`…), onglets en bas sur téléphone, menu latéral sur PC. Utilisable dès 360 px de large. CSP stricte, aucun script inline.

## Choix de conception
- Les dates sont des millisecondes Unix passées en paramètre au cœur, pour des tests déterministes.
- Le fuseau horaire vient de l'appareil (crate `jiff`).
- Toute nouvelle donnée partagée a au moins un test de fusion entre deux appareils (`fork()`, jamais `clone()`).

Le détail le plus fin (formats, bornes, protocoles) est dans [CLAUDE.md](../CLAUDE.md).
