# Installation

## Télécharger

Page **[Releases](https://github.com/shinytra/eve-et-lucas/releases/latest)** du dépôt.

### Windows

1. Télécharger `Eve-et-Lucas-…-Windows.exe` et le lancer.
2. Windows affiche « Windows a protégé votre ordinateur » (SmartScreen) car l'appli n'est pas signée par un éditeur payant : **Informations complémentaires**, puis **Exécuter quand même**.
3. L'appli tourne en tâche de fond : fermer la fenêtre la cache, l'icône de la barre des tâches permet de la rouvrir ou de la quitter, et son menu propose **Lancer au démarrage de l'ordinateur**.

### Android

1. Télécharger `Eve-et-Lucas-…-Android.apk` sur le téléphone (ARM 64 bits, presque tous les téléphones récents) et l'ouvrir, en autorisant l'installation depuis cette source.
2. Installer aussi l'appli **ntfy** (Play Store ou F-Droid) : elle permet aux autres appareils de sonner ou notifier même appli fermée.
3. Au premier lancement, choisir qui utilise le téléphone (Lucas ou Eve) ; modifiable ensuite dans **Paramètres**.
4. Les versions suivantes s'installent par-dessus, sans désinstaller.

## Appairer les appareils

1. Sur le PC : écran **Appareils**, **Appairer un appareil**. Un code `EL1:…` s'affiche (valable 10 minutes, usage unique).
2. Sur le téléphone : **Appareils**, **Rejoindre avec un code**, coller le code.
3. Les appareils déjà appairés sont appris automatiquement par les autres : pas besoin d'appairer chaque paire.

Ensuite, chaque modification part tout de suite vers les appareils joignables, et une synchro a lieu au moins toutes les minutes au premier plan. PC éteint, les téléphones se synchronisent directement entre eux.

## Activer les lieux et la sonnerie

Dans l'écran **Lieux et présence** (menu « Plus »), ajouter un lieu une fois sur place (jusqu'à 10 lieux, zone de 150 m) et accepter la position **« Toujours autoriser »**. Cocher « Annoncer l'arrivée » pour que les autres sonnent.

## Mises à jour

L'appli vérifie les nouvelles versions à l'ouverture et au retour au premier plan (au plus toutes les 6 h). Sur PC elle s'installe puis se relance ; sur téléphone elle est téléchargée, vérifiée, puis confirmée dans l'installeur d'Android (au besoin, autoriser « Installer des applis inconnues » la première fois).

## Où sont mes données ?

Dans le dossier de données de l'appli : `%APPDATA%\fr.eveetlucas.couple` (Windows), `~/.local/share/fr.eveetlucas.couple` (Linux), dossier privé de l'appli (Android). Pour essayer avec un autre dossier : variable `EVE_ET_LUCAS_DATA_DIR`.
