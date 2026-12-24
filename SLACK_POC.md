# POC : client branché sur le vrai Slack (API Web officielle)

## 1. Créer l'app Slack
https://api.slack.com/apps → Create New App → From a manifest → choisir un workspace de test → coller :

```yaml
display_information:
  name: rust-client-poc
oauth_config:
  scopes:
    user:
      - channels:read
      - channels:history
      - groups:read
      - groups:history
      - im:read
      - im:history
      - mpim:read
      - mpim:history
      - users:read
      - chat:write
      - reactions:read
      - reactions:write
```

Puis Install to Workspace → copier le **User OAuth Token** (`xoxp-…`).

## 2. Lancer (depuis le dossier rust-slack, zsh)

```bash
read -s "SLACK_USER_TOKEN?Token: " && export SLACK_USER_TOKEN
```

```bash
./target/release/fast_slack
```

Sans `SLACK_USER_TOKEN`, l'app revient au backend Stream d'origine.
Ne pas utiliser `--demo-send` ni `--demo-tour` sur un vrai workspace.

## Variante : session du navigateur (`xoxc` + cookie `d`)
Non officielle, contraire aux conditions de Slack. Ces deux valeurs donnent un accès complet au compte.

```bash
read -s "SLACK_XOXC?xoxc: " && read -s "SLACK_XOXD?xoxd: " && export SLACK_XOXC SLACK_XOXD && ./target/release/fast_slack
```

Elles restent en mémoire du shell, sans écriture sur disque. En cas de doute : déconnecter toutes les sessions Slack.

## Connexion par le navigateur (le plus simple pour l'utilisateur)

Une seule fois, par la personne qui distribue : créer une **nouvelle** app Slack avec ce manifest
(activer PKCE est irréversible, ne pas réutiliser une app existante).

```yaml
display_information:
  name: rust-client-login
oauth_config:
  pkce_enabled: true
  redirect_urls:
    - http://localhost:53682/callback
  scopes:
    user: [channels:read, channels:history, groups:read, groups:history, im:read, im:history,
           mpim:read, mpim:history, users:read, chat:write, reactions:read, reactions:write]
```

Puis compiler avec le Client ID (public, pas de secret) :

```bash
SLACK_CLIENT_ID=123.456 cargo build --release --bin fast_slack
```

L'utilisateur lance l'app, clique « Autoriser » dans son navigateur, c'est fini.
La session est gardée dans le Trousseau. `./target/release/fast_slack --logout` l'efface.
Non testé contre le vrai Slack : la doc se contredit sur l'acceptation de `http://localhost`.
Pas de catégories ni de statut « en ligne » avec ce mode.

## Connexion par fenêtre intégrée (non officielle, pour son propre compte)

Lancer `./target/release/fast_slack` sans aucune variable : une fenêtre Slack s'ouvre, on se connecte,
la session est rangée dans le Trousseau. Aux lancements suivants, rien à faire.
`--logout` efface la session et les cookies de la fenêtre (Google compris). Forcer la fenêtre : `--login`.
Contraire aux conditions de Slack ; donne un accès complet au compte.

## Périmètre
- Oui : channels, DMs, lecture (50 derniers), envoi, threads, réactions, rafraîchissement toutes les 5 s.
- Non : huddles, canvas (modifs locales seulement), "écrit...", non-lus, marquage lu, fichiers.
- Un `@nom` tapé part en texte simple : personne n'est notifié.
- `*gras*` et les blocs ``` de Slack s'affichent bruts. Un message avec seulement des fichiers ou des blocs peut paraître vide.
- Le nom "Stream HQ" et le look d'origine sont conservés.
