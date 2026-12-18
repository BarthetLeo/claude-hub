# claude-hub

Application de bureau Windows, **100 % Rust natif** (egui, sans navigateur intégré), pour gérer **plusieurs comptes Claude** et **plusieurs sessions Claude Code** en parallèle, chacune dans son propre terminal.

- Un compte = un dossier de configuration Claude Code isolé (`CLAUDE_CONFIG_DIR`). Vous vous connectez vous-même à chaque compte avec la connexion officielle de Claude Code ; l'app ne lit ni ne stocke jamais vos identifiants.
- Une session = le binaire `claude` officiel, non modifié, lancé dans un terminal intégré.
- Priorité : peu de mémoire et de processeur (aucun rafraîchissement continu de l'écran, un seul exe de quelques Mo).

> Projet personnel, non affilié à Anthropic. « Claude » et « Claude Code » sont des marques d'Anthropic.

## Fonctionnalités

**Comptes et sessions**
- Plusieurs comptes Claude (Pro / Max), chacun avec sa couleur. À la création d'un compte, une fenêtre de connexion lance `claude auth login` ; l'état « connecté » est vérifié avec `claude auth status`.
- Sessions listées dans la barre latérale, groupées par compte : « + » à côté d'un compte pour lancer une session dessus, ✕ ou clic droit pour la fermer.
- Options de lancement : modèle, effort, mode de permission, prompt de départ, worktree git isolé (`--worktree`). Presets réutilisables.
- **Mémoire des sessions** : les sessions ouvertes sont rouvertes au démarrage, et chaque conversation reprend là où elle en était (`--resume`).
- **Renommer une session** : bouton « Renommer » (ou double-clic sur le nom) dans le bandeau en haut de la session ; Entrée valide, Échap annule. Le nom est gardé au redémarrage, et aussi quand la conversation est reprise depuis l'historique.
- **Historique** (Ctrl+Maj+H) : recherche dans toutes les conversations passées de tous les comptes, puis reprise.
- **Changer de compte** : une conversation peut être reprise sur un autre de vos comptes, toujours à votre demande (rien n'est automatique).

**Suivi en direct** (hooks et statusline de Claude Code)
- État de chaque session : ● en cours, ▲ attend une permission, ✓ terminée, ○ au prompt, ■ arrêtée.
- **Sous-agents** : quand Claude lance des sous-agents, l'écran se divise : terminal principal en haut, un panneau par sous-agent en dessous (description, action en cours, dernières étapes, réponse finale) ; jusqu'à 8 visibles, défilement au-delà.
- Panneau de droite : modèle, remplissage du contexte, coût, limites 5 h / 7 jours de l'abonnement, branche git, plugins et skills disponibles.
- Usage par compte (mini-barres dans la barre latérale) et notifications Windows quand une session attend une permission ou a terminé.

**Outils**
- Glisser-déposer de fichiers sur un terminal (insère `@chemin`), bouton « Joindre », collage d'image (Alt+V transmis à Claude Code).
- Diff des modifications de la session (Ctrl+Maj+D), envoi d'un même prompt à plusieurs sessions (Ctrl+Maj+Entrée), palette de commandes (Ctrl+K).
- Configuration par compte : `CLAUDE.md`, `settings.json`, permissions, agents, serveurs MCP (via `claude mcp`), **plugins et skills** (activer / désactiver).
- Bouton « Afficher / Masquer les modifications (/diff) » au-dessus du terminal : ouvre ou ferme le panneau des fichiers modifiés de Claude Code (largeur : Ctrl+X puis ← / →).
- Souris transmise à Claude Code en plein écran (molette, clics) ; **Maj + glisser** pour sélectionner du texte.
- Thème sombre et clair ; écran divisible (Ctrl+\\).

## Prérequis

- Windows 10 (1809 ou plus récent) ou Windows 11.
- [Claude Code](https://code.claude.com) installé, avec `claude.exe` (ou `claude.cmd`) dans le `PATH`.
- Un abonnement Claude par compte que vous ajoutez.

## Installation

**Version portable** : construisez le zip avec `scripts/package.ps1` (voir plus bas), décompressez-le où vous voulez et lancez `claude-hub.exe`. Il n'y a pas d'installateur.

**Depuis les sources** :

```powershell
git clone <url-du-dépôt>
cd claude-hub
cargo build --release
.\target\release\claude-hub.exe
```

La version de Rust est fixée par `rust-toolchain.toml` (installée automatiquement par `rustup`). Il faut les outils de compilation MSVC (Visual Studio Build Tools) ; le SDK Windows sert à intégrer l'icône dans l'exe.

## Premiers pas

1. **« + Compte »** en haut de la barre latérale : donnez un nom et une couleur. Une fenêtre de connexion s'ouvre ; connectez-vous dans le navigateur, puis attendez « Connecté ✓ ».
2. **« + » à côté du compte** : choisissez le dossier de travail (et, si vous voulez, modèle, effort, permissions…), puis « Lancer ».
3. Pour aller plus vite ensuite : **Ctrl+K** ouvre la palette de toutes les actions.

## Raccourcis

| Raccourci | Action |
|---|---|
| Ctrl+N | Nouvelle session |
| Ctrl+K | Palette de commandes |
| Ctrl+Maj+H | Historique des sessions |
| Ctrl+Maj+D | Diff de la session active |
| Ctrl+Maj+Entrée | Envoi groupé |
| Ctrl+Maj+B / Ctrl+Maj+J | Replier la barre latérale / le panneau de droite |
| Ctrl+Maj+T | Thème clair / sombre |
| Ctrl+Tab, Ctrl+1…9 | Changer de session |
| Ctrl+\\ | Diviser l'écran |
| Ctrl+W | Fermer la session (confirmation si elle tourne) |
| Ctrl+Maj+C / Ctrl+Maj+V | Copier la sélection / coller |

Les autres touches (Ctrl+C, Ctrl+B, Ctrl+J…) restent à Claude Code.

## Données et vie privée

Tout est stocké localement, dans `%APPDATA%\claude-hub` :

| Chemin | Contenu |
|---|---|
| `config.toml` | Comptes (nom, couleur), presets, thème, sessions ouvertes, derniers pourcentages d'usage |
| `accounts\<compte>\` | Le `CLAUDE_CONFIG_DIR` du compte, géré par Claude Code lui-même (connexion, conversations, réglages) |
| `run\` | Fichiers temporaires d'échange avec les hooks, vidés au démarrage |

L'app :
- n'ouvre jamais les fichiers d'identifiants de Claude Code (`.credentials.json`, `.claude.json`) ;
- ne fait aucune requête réseau elle-même ;
- ajoute ses hooks et sa statusline au `settings.json` de chaque compte, sans toucher à vos réglages existants (une statusline personnelle n'est jamais remplacée).

## Utilisation responsable

Les abonnements Claude sont personnels, et leurs limites d'usage supposent un usage ordinaire et individuel. Cette app sert à organiser **vos propres comptes** ; elle ne partage pas d'abonnement et ne bascule jamais automatiquement d'un compte à l'autre quand une limite est atteinte. Respectez les [conditions d'utilisation](https://www.anthropic.com/legal/consumer-terms) et la [politique d'usage](https://www.anthropic.com/legal/aup) d'Anthropic.

## Fonctionnement

- **Terminal** : `alacritty_terminal` (émulation + pseudo-console Windows ConPTY), rendu maison dans egui. Chaque terminal rattache son processus à un Job Object Windows : fermer une session ou quitter l'app arrête aussi tout ce qu'elle a lancé.
- **Suivi** : l'exe de l'app sert aussi de commande de hook (`claude-hub.exe hook`) et de statusline (`claude-hub.exe statusline`). Ces modes, sans fenêtre, écrivent les événements dans un fichier par session ; un thread les lit et met à jour l'interface.
- **Onglets et divisions** : `egui_dock`.

Arborescence principale :

```
src/
  app.rs           état global, raccourcis, mise en page
  terminal/        PTY, émulation, rendu et clavier du terminal
  bridge/          modes hook / statusline, installation des hooks, veille des fichiers
  insights.rs      état d'une session déduit des hooks (sous-agents, permissions…)
  launch.rs        lancement de claude pour un compte
  history.rs       historique des conversations
  plugins.rs       plugins et skills d'un compte
  ui/              barre latérale, panneaux, dialogues, fenêtres
tests/             tests d'intégration (PTY réels, interface egui sans fenêtre)
```

## Développement

```powershell
cargo test                                  # tests unitaires et d'intégration
cargo clippy --all-targets -- -D warnings   # lint
powershell -NoProfile -File scripts/package.ps1   # build release + dist\claude-hub-<version>.zip
```

Les tests de l'interface tournent sans ouvrir de fenêtre (egui sans affichage) et lancent `cmd.exe` à la place de `claude`. Quelques tests ignorés par défaut utilisent le vrai Claude Code ou vos fichiers locaux :

```powershell
cargo test --test terminal_spawn real_claude -- --ignored
```

`docs/ui-maquette.md` décrit la maquette et les choix visuels (palette, états, raccourcis).

## Licence

[MIT](LICENSE)
