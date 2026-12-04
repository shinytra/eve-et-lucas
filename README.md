# Eve & Lucas 💞

Une appli de couple pour **Android** et **PC**, faite maison pour Eve et Lucas : notes, tâches, dates importantes, photos, lieux, musiques, animés… le tout partagé directement entre nos appareils, **sans serveur ni compte**.

<p align="center">
  <img src="docs/captures/accueil-telephone.png" width="190" alt="Accueil">
  <img src="docs/captures/taches-telephone.png" width="190" alt="Tâches par groupes">
  <img src="docs/captures/galerie-telephone.png" width="190" alt="Galerie photos">
  <img src="docs/captures/dates-telephone.png" width="190" alt="Dates importantes">
</p>

Écrite en **Rust** avec [Tauri 2](https://tauri.app) : un seul code pour Windows, Linux et Android. Nos données restent chez nous : les appareils se synchronisent de pair à pair ([iroh](https://iroh.computer) + [Automerge](https://automerge.org)), chiffré de bout en bout. Le PC, allumé presque tout le temps, sert de « boîte aux lettres » et garde une copie de tout.

## Ce que l'appli fait

| | |
|---|---|
| 📝 **Notes** | Notes partagées, fusionnées sans rien perdre même si l'on écrit chacun de son côté, hors ligne. |
| ✅ **Tâches** | Heure prévue, durée, **groupes repliables** (« Travail »…), **répétition** (tous les jours ou certains jours), rappels par notification. |
| 🎉 **Dates importantes** | Anniversaire de couple, anniversaires, fêtes : compte à rebours et rappel à 9 h. |
| 🖼️ **Galerie** | Photos en vrac ou rangées dans des **albums**, visionneuse, vignettes à la volée. |
| 📁 **Fichiers** | Envoi direct d'un appareil à l'autre (500 Mo au plus), le PC garde tout. |
| 📍 **Lieux et présence** | Plusieurs lieux nommés par personne (maison, université…), « où est Eve », **sonnerie à l'arrivée**, même appli fermée. |
| 🔔 **Notifications réglables** | Chaque appareil choisit les nouveautés qu'il veut voir (notes, tâches, dates, animés, fichiers, musiques), appli fermée comprise. |
| 🧩 **Widgets Android** | Tâches à cocher, où sont les autres, prochaine date ; et un **widget photo** (images et GIF partagés). |
| 🎨 **Thèmes « verre dépoli »** | 8 préréglages, réglages fins, image de fond, **couleurs tirées de l'image**, codes de thème à partager. |
| 📺 **Animés** | Recherche AniList, épisode où l'on s'est arrêtés, statut, affiches gardées hors ligne. |
| 🎵 **Musiques** | Un morceau YouTube Music recommandé à la fois, depuis le menu Partager d'Android. |
| ⬆️ **Mise à jour intégrée** | Automatique sur PC, téléchargée puis confirmée dans l'installeur d'Android sur téléphone. |

Le détail de chaque fonctionnalité est dans **[docs/fonctionnalites.md](docs/fonctionnalites.md)**.

<p align="center">
  <img src="docs/captures/themes.png" width="640" alt="Préréglages de thèmes">
</p>

## Installer

Les fichiers sont sur la page **[Releases](https://github.com/shinytra/eve-et-lucas/releases/latest)** :

- **Windows** : installateur `…-Windows.exe`.
- **Android** : `…-Android.apk` (téléphones ARM 64 bits), à installer en autorisant la source.

Ensuite, les mises à jour se proposent dans l'appli. Pas à pas (SmartScreen, appairage, ntfy, permissions) : **[docs/installation.md](docs/installation.md)**.

## Comment ça marche

```
 Téléphone de Lucas ◄──────► PC (boîte aux lettres) ◄──────► Téléphone d'Eve
          ▲                                                        ▲
          └────────────── synchro directe si le PC est éteint ─────┘
```

- **`crates/couple-core`** : toutes les données et règles métier, testées, sans réseau ni Tauri. Un document Automerge par fonctionnalité.
- **`crates/couple-sync`** : synchro P2P avec iroh, appairage par code, partage de fichiers.
- **`apps/desktop`** : l'appli Tauri (interface web sans étape de build + plomberie Rust).
- **`plugins/`** : plugins Tauri maison en Kotlin pour ce que Rust ne peut pas faire sur Android (géofencing, widgets, menu Partager, installation d'APK).

Explications complètes : **[docs/architecture.md](docs/architecture.md)**.

## Développer

```sh
cargo run -p eve-et-lucas-desktop   # lance l'appli PC
cargo test --workspace              # tests du cœur
```

Compiler, tester, publier une version et contribuer : **[docs/developpement.md](docs/developpement.md)**. Les conventions du projet et la feuille de route sont dans [CLAUDE.md](CLAUDE.md).

## Vie privée

Pas de compte, pas de serveur à nous. Seuls services tiers : le relais et l'annuaire publics d'iroh (n0) pour joindre les appareils, **ntfy.sh** pour réveiller les téléphones (messages chiffrés, illisibles pour le serveur), AniList et YouTube pour les animés et musiques. Tout le reste reste sur nos appareils.

## Licence

MIT : voir le fichier [LICENSE](LICENSE).
