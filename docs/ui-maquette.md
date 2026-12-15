# Maquette UI : claude-hub

> Rendu 100 % egui, pas de webview. Tout ce qui est marqué *(proposition)* reste à valider sur un premier rendu.

## 1. Direction

| Axe | Choix | Pourquoi |
|---|---|---|
| Style | **Minimal / suisse, dense** (`density 8/10`, `variance 3/10`, `motion 2/10`) | Outil de travail : vitesse de lecture et clavier avant tout. Pas d'effets (ombres floues, dégradés, verre) : coût GPU/RAM pour rien |
| Motif | **App shell** : barre latérale + zone de travail + panneau de détail | Motif recommandé pour les outils internes / IDE |
| Thème | **Sombre par défaut + clair** | Anti-pattern relevé : « clair par défaut » pour un outil dev |
| Animations | Aucune, sauf survol/focus instantanés (egui ne redessine qu'à la demande) | Priorité RAM/CPU ; `motion 2/10` |

## 2. Disposition

Modèle d'onglets **validé le 2026-12-14 (choix A)** : **une session = un onglet** ; on glisse un onglet sur un bord pour diviser (type VS Code, crate `egui_dock` à vérifier). L'alternative B (onglet = espace de travail avec grille interne) est écartée.

```
┌─ claude-hub ─────────────────────────────────────── [⌘ Ctrl+K Rechercher…] ◐ ─ □ ✕ ┐
├────────────────┬───────────────────────────────────────────────────┬────────────────┤
│ COMPTES      + │ ┃● api-refactor  ✕ ┃● tests  ✕ │ ┃● docs  ✕ │  +   │ CONTEXTE     › │
│                ├───────────────────────────┬───────────────────────┤                │
│ ▾ ■ Perso  Max │┃                          │┃                      │ Session        │
│     ● api-ref  │┃ ╭ Claude Code            │┃ ╭ Claude Code        │  api-refactor  │
│     ▲ tests  2 │┃ │ > _                    │┃ │ > _                │  Compte ■ Perso│
│ ▾ ■ Pro    Pro │┃ ╰                        │┃ ╰                    │ Dossier        │
│     ✓ docs     │┃                          │┃                      │  D:\Code\api   │
│     ○ review   │┃                          │┃                      │ Branche        │
│                │┃                          │┃                      │  feat/auth  ↑2 │
│                │┃                          │┃                      │ Fichiers (3)   │
│                ├───────────────────────────┼───────────────────────┤  M src/auth.rs │
│                │ ● opus · feat/auth · ▓▓▓▓░ 42%│ ✓ sonnet · main · ▓░░ 12%│  A src/jwt.rs  │
│                │                           │                       │ Contexte ▓▓▓▓░ │
│ ⚙ Réglages     │                           │                       │ Limite 5 h ▓░░ │
├────────────────┴───────────────────────────┴───────────────────────┴────────────────┤
│ 3 sessions · 1 attend une permission                              Perso ■  Pro ■    │
└─────────────────────────────────────────────────────────────────────────────────────┘
 ┃ / ■ = couleur du compte     ● ▲ ✓ ○ = état de la session (forme + couleur, voir §5)
```

Dimensions *(proposition)* : barre latérale 220 px (repliée : 44 px), panneau contexte 260 px, barre d'onglets 30 px, barre d'état terminal 22 px, barre globale 22 px. Tous redimensionnables, mémorisés dans la config.

### Barre latérale repliée (Ctrl+Maj+B)

```
┌────┐
│ ■  │  ← pastille compte (initiale dedans : « P »)
│ ●  │  ← sessions = icône d'état
│ ▲2 │
│ ■  │
│ ✓  │
│ ○  │
│    │
│ ⚙  │
└────┘   survol = infobulle « Perso · api-refactor · en cours »
```

## 3. Écrans secondaires

### Lancer une session (Ctrl+N ou « + » d'un onglet)

```
┌─ Nouvelle session ───────────────────────────────┐
│ Preset     [ Aucun                         ▾ ]   │
│ Compte     [ ■ Perso (Max)                 ▾ ]   │
│ Dossier    [ D:\Code\api              ] [ … ]    │
│ Nom        [ api-refactor                    ]   │
│ Modèle     [ défaut ▾ ]   Permissions [ défaut ▾]│
│ Prompt de départ (facultatif)                    │
│ [                                            ]   │
│                        [ Annuler ]  [ Lancer ⏎ ] │
└──────────────────────────────────────────────────┘
```
Libellés toujours visibles (pas de placeholder seul) ; erreur sous le champ concerné (« dossier introuvable ») ; Entrée = Lancer, Échap = Annuler ; focus initial sur Compte.

### Ajouter un compte

Nom + couleur (6 pastilles) → l'app crée le dossier `CLAUDE_CONFIG_DIR` et ouvre un onglet terminal `claude` pour que l'utilisateur fasse `/login` lui-même. L'app ne lit ni ne stocke aucun identifiant.

### État vide (aucun compte)

```
            Aucun compte configuré
   Ajoute un compte Claude pour lancer des sessions.
               [ + Ajouter un compte ]
```

### Glisser-déposer de fichiers sur un terminal

Pendant le survol : voile semi-opaque sur le terminal visé + bordure accent 2 px + texte « Déposer pour insérer @chemin ». Au dépôt : chemins insérés dans le PTY, rien n'est envoyé.

## 4. Palette

Base neutre légèrement chaude (v1), conservée plutôt que le bleu ardoise proposé par le design system : les couleurs de compte restent ainsi les seules couleurs fortes de l'écran. Contrastes vérifiés (WCAG AA : texte 4,5:1, éléments d'interface 3:1).

| Jeton | Sombre | Clair | Note |
|---|---|---|---|
| `bg` fond principal / terminal | `#1A1A1A` | `#FAFAF7` | |
| `panel` barres, panneaux | `#222222` | `#F0EFEA` | |
| `panel_hover` survol | `#2C2C2C` | `#E6E4DD` | |
| `border` | `#3A3A3A` | `#D9D7CF` | |
| `text` | `#E6E6E6` | `#1F1F1F` | |
| `text_muted` | `#8C8C8C` (4,7:1 sur panel) | `#6B6B6B` (4,6:1) | |
| `accent` sélection, focus | `#D97757` (5,6:1) | **`#A9502F`** (5,2:1) | v1 `#C15F3C` = 4,0:1 en clair : **insuffisant**, corrigé |
| `focus_ring` | accent, 2 px | accent, 2 px | Toujours visible au clavier |
| `danger` | `#EF4444` | `#C62828` | Arrêt, erreur |

### Couleurs de compte

6 couleurs, chacune avec une variante foncée pour le thème clair (un liseré jaune clair sur fond blanc fait < 3:1) :

| Nom | Sombre | Clair |
|---|---|---|
| Orange | `#D97757` | `#B8582F` |
| Bleu | `#5B9BD5` | `#2F6FA8` |
| Vert | `#6BBF7A` | `#3C8A4A` |
| Violet | `#B48EDB` | `#7A4FB0` |
| Jaune | `#E0B44C` | `#9A7414` |
| Rose | `#E06C8A` | `#B03A5B` |

La couleur de compte n'est **jamais seule** : toujours accompagnée du nom (onglet en survol, en-tête de barre latérale) ou de l'initiale dans la pastille.

## 5. États d'une session

Règle UX : ne pas porter une information par la couleur seule. Et les couleurs de compte (vert, orange…) ne doivent pas être confondues avec les états. Donc **chaque état a une forme distincte**, dessinée au `Painter` egui (pas d'emoji, pas de police d'icônes à charger) :

| État | Forme | Couleur | Source |
|---|---|---|---|
| En cours de travail | ● disque plein | `text` (neutre) | sortie PTY active |
| Attend permission / réponse | ▲ triangle | ambre `#E0A030` + compteur | hook `Notification` |
| Terminée, non consultée | ✓ coche | `text` | hook `Stop` |
| Inactive / au prompt | ○ cercle vide | `text_muted` | |
| Arrêtée / erreur | ■ carré | `danger` | processus terminé |

L'onglet d'une session « ▲ » clignote une fois puis reste marqué ; la barre globale compte les sessions en attente.

## 6. Typographie

| Usage | Police | Taille *(proposition)* |
|---|---|---|
| UI | police par défaut d'egui (aucune police ajoutée) | 13,5 px ; titres de section 11,5 px en capitales, `text_muted` |
| Terminal | **Cascadia Mono chargée depuis `C:\Windows\Fonts`** si présente (Windows 11), sinon mono intégrée d'egui | 13 px, interligne 1,2 |
| Barres d'état | UI | 12 px (minimum) |

Le design system proposait JetBrains Mono partout : écarté (police à embarquer = RAM et poids du binaire ; une police mono pour toute l'UI nuit à la lecture). Cascadia Mono ne coûte rien car elle est déjà sur le système.

## 7. Espacements et formes

- Grille de 4 px : marges 4 / 8 / 12 / 16 px. `item_spacing` egui 8×4.
- Coins : 4 px (boutons, champs), 0 px (panneaux, terminaux).
- Bordures 1 px `border`. Pas d'ombres, sauf fenêtres modales (ombre légère egui par défaut).
- Liseré de compte : 3 px à gauche de l'onglet et du terminal.
- Cibles cliquables : 24 px de haut minimum (desktop, souris).

## 8. Clavier

Toute action est faisable sans souris ; le focus est toujours visible (anneau accent 2 px).

| Raccourci | Action |
|---|---|
| Ctrl+K | Palette de commandes |
| Ctrl+N | Nouvelle session |
| Ctrl+Maj+B | Replier la barre latérale (Ctrl+B reste à Claude Code : tâche en arrière-plan) |
| Ctrl+Maj+J | Replier le panneau contexte (Ctrl+J reste à Claude Code : saut de ligne) |
| Ctrl+Tab / Ctrl+Maj+Tab | Onglet suivant / précédent |
| Ctrl+1…9 | Aller à l'onglet n |
| Ctrl+\ | Diviser à droite |
| Ctrl+W | Fermer l'onglet (confirmation si la session tourne) |
| Ctrl+Maj+C / V | Copier / coller dans le terminal |

Quand un terminal a le focus, il reçoit toutes les touches sauf ces raccourcis (Ctrl+C reste envoyé à Claude Code).

## 9. Checklist avant livraison 

- [ ] Contraste ≥ 4,5:1 pour le texte, ≥ 3:1 pour liserés et icônes, dans les deux thèmes
- [ ] Anneau de focus visible sur chaque contrôle
- [ ] Aucune information portée par la couleur seule
- [ ] Pas d'emoji comme icônes
- [ ] Retour de survol sur tout élément cliquable
- [ ] Libellés visibles dans les formulaires, erreurs près du champ
- [ ] Redessin uniquement sur événement (pas de boucle continue)
