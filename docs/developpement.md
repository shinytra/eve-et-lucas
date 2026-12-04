# Développement

## Prérequis
- [Rust](https://rustup.rs) (1.90 ou plus récent).
- **Windows** : WebView2, déjà présent sur Windows 10/11.
- **Linux** : `libwebkit2gtk-4.1-dev libayatana-appindicator3-dev librsvg2-dev libxdo-dev`.
- **Android** (facultatif, la CI construit l'APK) : SDK, NDK (`NDK_HOME`), Node.js 20+, CLI Tauri (`cargo install tauri-cli --version "^2"`).

## Commandes

```sh
cargo run -p eve-et-lucas-desktop                  # lance l'appli PC
EVE_ET_LUCAS_DATA_DIR=/tmp/essai cargo run -p eve-et-lucas-desktop   # autre dossier de données
cargo fmt --all
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace                             # tests du cœur et de la synchro
```

Tests de bout en bout (appli lancée avec `--features mcp-bridge`, jamais dans une version distribuée) :

```sh
cd apps/desktop/e2e && npm install && npm test
```

Android :

```sh
cd apps/desktop/src-tauri && npm ci && npm run tauri -- android init   # génère gen/android (non versionné)
cargo tauri android dev
cargo tauri android build --debug --apk --target aarch64
```

Les fichiers de `ui/` sont intégrés au binaire à la compilation : recompiler avant un test de bout en bout.

## Intégration continue
Les workflows de `.github/workflows/` : **CI** (format, clippy, tests, cargo-deny pour failles, licences et provenance des dépendances), **Android** (APK de test, gardé 14 jours) et **Version à télécharger** (publication).

## Publier une version
1. Monter `version` dans `apps/desktop/src-tauri/tauri.conf.json` (et le `Cargo.toml` de l'appli). Android refuse une mise à jour dont la version est plus ancienne.
2. Lancer le workflow **Version à télécharger** (onglet Actions) ou pousser une étiquette `vX.Y.Z` égale à cette version.
3. Il construit l'installateur Windows (NSIS) et l'APK signé, puis crée la Release avec `latest.json`, que les appareils lisent pour se mettre à jour.

Secrets du dépôt nécessaires : `ANDROID_KEYSTORE` (fichier `.jks` en base64, alias `eve-et-lucas`), `ANDROID_KEYSTORE_PASSWORD`, `TAURI_SIGNING_PRIVATE_KEY` et `TAURI_SIGNING_PRIVATE_KEY_PASSWORD` (signature de la mise à jour du PC). Les clés sont les mêmes à chaque version : **les garder précieusement**, sinon il faudrait désinstaller l'appli sur chaque appareil. Pour créer la clé Android :

```sh
keytool -genkeypair -keystore eve-et-lucas.jks -storetype PKCS12 -alias eve-et-lucas \
  -keyalg RSA -keysize 4096 -validity 10000 -dname "CN=Eve et Lucas"
base64 -w0 eve-et-lucas.jks
```

Ne jamais changer `RELEASES_REPO` (`couple_core::update`) une fois une version avec mise à jour installée : les appareils ne trouveraient plus les versions.

## Contribuer
- Petites PR, une fonctionnalité à la fois, description de PR en français.
- Textes de l'interface, erreurs et commentaires en français ; pas de `unwrap()` hors tests.
- Toute nouvelle donnée partagée : tests dans le cœur, dont un test de fusion entre deux appareils.
- Avant un commit : `cargo fmt`, `cargo clippy` et `cargo test` (la CI fait la même chose).
- Les conventions complètes sont dans [CLAUDE.md](../CLAUDE.md), qui sert aussi de guide à Claude Code (plugins, serveurs MCP, skills `verifier` et `nouvelle-fonctionnalite`).

## Dépôts qui ont inspiré le projet
iroh, iroh-blobs, Automerge et autosurgeon (synchro), `tauri-apps/plugins-workspace` (plugins), `home-assistant/android` et `owntracks/android` (géofencing).
