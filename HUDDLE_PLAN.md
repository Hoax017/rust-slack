# Huddles Slack dans Fast Slack

## Ce qu'on sait
Rapporté par des projets tiers ([slk](https://github.com/alejoacelas/slk/blob/main/slk/media/NOTES.md), [coolton](https://github.com/itzmetanjim/coolton)), **pas vérifié par nous**. Faits repris, aucun code copié (licences).

- Aucune API publique. Média = Amazon Chime.
- `rooms.join` (form : `token`, `channel_id`, `regions`, `multidevice`) sur l'URL du workspace, avec cookie `d`.
  Réponse : `call.call_id`, `call.free_willy.{meeting,attendee}` (`JoinToken`).
- `rooms.join` **démarre** un huddle s'il n'y en a pas (sonne en DM).
- Huddle en cours : message `subtype: huddle_thread` avec `room` (`has_ended`, `date_end`).
- On n'est « dans le huddle » qu'une fois la session Chime connectée.
- Audio distant : une seule piste mixée. Caméras et partages : pistes vidéo séparées.
- Quitter : arrêter la session Chime.

## Architecture
```
bouton Huddle -> slack_service (Rust, token + cookie)
                   | rooms.join
                   v  meeting + attendee (stdin, jamais sur disque)
                fast_slack --huddle  (processus fils : fenêtre WKWebView)
                   amazon-chime-sdk-js (Apache-2.0) -> *.chime.aws
                   <- commandes mic/deafen/camera/leave (stdin)
                   -> état (stdout) -> HuddleSnapshot -> mini-barre existante
```
- SDK officiel : pas de client Chime natif à écrire. Vidéo presque gratuite.
- Token et cookie ne quittent jamais le processus principal.
- Repli si WKWebView échoue : client natif (protobuf + WebRTC). Beaucoup plus gros.
- Backend Stream d'origine inchangé.

## Découvert (2026-12-24, sur ce Mac)
- WKWebView + schéma `fastslack://` : contexte sécurisé, WebRTC, SDK Chime « supporté ».
- `mediaDevices` n'existe que dans un `.app` avec `NSMicrophoneUsageDescription` (pas avec `cargo run`).
- Le SDK doit être importé depuis son index (imports profonds = cycle). SDK messagerie AWS remplacé par un bouchon.

## À découvrir (essai réel)
- `rooms.join` marche-t-il avec notre session (surtout Enterprise Grid) ?
- Chime : connexion, micro, son distant dans WKWebView.
- Format de `ExternalUserId` (noms des participants).

## Risques
- Conditions de Slack : API non officielle (accepté par l'utilisateur).
- Endpoints internes : peuvent casser sans prévenir.
- Démarrer un huddle par erreur : on vérifie qu'il y en a un en cours avant `rooms.join`.
- Processus tué brutalement : participant fantôme ~2 min.
- `JoinToken` = secret : pipe uniquement, pas de log.

## Checklist
- [x] Étude protocole
- [x] Ce plan
- [x] Bundle Chime SDK embarqué (`cargo build` sans node ; `npm run build` dans `huddle-web/` pour le refaire)
- [x] Fenêtre `--huddle` : page chargée, contexte sécurisé, `mediaDevices`, `RTCPeerConnection`, SDK supporté (`--huddle-probe` depuis le `.app`)
- [x] `Info.plist` : usage micro et caméra
- [x] Détection d'un huddle en cours (100 derniers messages ; testé sur faux serveur)
- [x] `rooms.join` + contrôle des hôtes `*.chime.aws` (faux serveur seulement)
- [x] Pont processus fils (JSON ligne à ligne) -> `HuddleSnapshot` (faux processus)
- [x] Boutons existants reliés : rejoindre, quitter, micro, sourdine, caméra (pas cliqués dans l'app)
- [x] Tests (faux serveur Slack)
- [x] `cargo test --workspace` + DMG
- [ ] **Essai réel (utilisateur)** : rejoint, visible dans les participants
- [ ] **Essai réel** : audio entendu dans les deux sens
- [ ] **Essai réel** : vidéo et partage d'écran reçus

## Bloqué par
Un vrai huddle : accord de l'utilisateur + un 2e participant. **Jamais vérifié contre le vrai Slack** : `rooms.join`, connexion Chime, capture micro, son distant.
Limite : un huddle dont le message est au-delà des 100 derniers du canal est refusé.

## Essai à faire
1. Quitter Fast Slack, installer le DMG `dist/Fast Slack.dmg` (une ancienne copie n'a pas les huddles).
2. Canal privé de test avec une personne d'accord (ou un 2e compte), qui démarre le huddle depuis le Slack officiel.
3. Fast Slack : ouvrir ce canal, bouton casque, accepter le micro. Garder la fenêtre « Huddle » visible.
4. Vérifier : visible dans ses participants, voix dans les deux sens, puis caméra.
5. En cas d'échec : recopier le bandeau rouge (aucun secret dedans).

Option (même compte sur téléphone) : simple test de fumée, un échec ne prouve rien.

## Plus tard (hors périmètre actuel)
- [x] Démarrer un huddle (2e clic sous 15 s ; pas encore essayé contre le vrai Slack)
- [ ] Bannière « huddle en cours » dans le canal
- [ ] Noms des participants, choix micro / haut-parleur
