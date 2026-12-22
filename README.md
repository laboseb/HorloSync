<p align="center"><img src="docs/img/horlosync.png" width="112" alt="HorloSync"></p>

<h1 align="center">HorloSync</h1>

<p align="center"><b>L'heure juste, sans y penser.</b><br>
Synchronisation de l'heure du PC pour Windows 10, 11 et Windows Server 2012 à 2025.</p>

<p align="center"><a href="https://github.com/laboseb/HorloSync/releases/latest"><b>Télécharger l'installeur</b></a> · Freeware · Sources sous licence GNU GPL v3</p>

![Écran de démarrage](docs/img/splash.png)

HorloSync est un petit programme résident écrit en Rust. Il compare l'heure du PC à celle d'un serveur de référence toutes les 3 heures, au démarrage et à la sortie de veille, puis la corrige si besoin.

| Page État | Aide intégrée |
|---|---|
| ![État](docs/img/etat.png) | ![Aide](docs/img/aide.png) |
| **Choix des serveurs Internet** | **Horloge du bureau** |
| ![Serveurs](docs/img/serveurs.png) | ![Horloge du bureau](docs/img/bureau.png) |

## Fonctions

- **Source de l'heure** : contrôleur de domaine si le PC est dans un domaine, sinon serveurs NTP Internet (UDP 123).
- **Correction selon l'écart** : rien sous 0,05 s, en douceur jusqu'à 1 s, d'un coup au-delà, et avec votre accord au-delà de 5 minutes.
- **Respect du domaine** : sur un PC membre, la correction est demandée au service de temps Windows. L'heure d'un contrôleur de domaine n'est jamais réglée directement.
- **Huit serveurs publics proposés**, dont l'Observatoire de Paris, la PTB (Allemagne) et METAS (Suisse). Les serveurs de Google s'utilisent seuls.
- **Noms des contrôleurs de domaine masqués** à l'écran, dans le Registre et dans le journal.
- **Protection anti-Quitter** : l'icône fermée de force revient en quelques secondes.
- **Journal** exportable en CSV, conservé de 30 à 365 jours.
- **Horloge du bureau** facultative : police, taille, couleur, opacité de 5 à 95 %, avec ou sans cadre.
- **Déploiement** : installation silencieuse et réglages par GPO.
- Aucune donnée envoyée : HorloSync ne fait qu'interroger les serveurs de temps.

## Installer

Lancez `HorloSync-Setup.exe` en administrateur. Pour une installation silencieuse :

```
HorloSync-Setup.exe /VERYSILENT /NORESTART
```

Le setup n'est pas signé : Windows SmartScreen peut afficher un avertissement. L'empreinte SHA-256 est jointe à chaque Release.

## Compiler

Prérequis : Visual Studio (outils C++), [Rust](https://rustup.rs) et Inno Setup 7.1.

```
COMPILER.cmd      -> livraison\HorloSync.exe
CREER_SETUP.cmd   -> livraison\HorloSync-Setup.exe
```

Rust 1.77.2 est imposé : c'est la dernière version dont les programmes fonctionnent encore sur Windows Server 2012. Les réglages de déploiement sont décrits dans [LISEZ-MOI.txt](LISEZ-MOI.txt).

### Code administrateur

Le bouton « Démasquer » affiche les noms réels des contrôleurs de domaine contre un code. Les versions publiées ici sont compilées sans code : les noms y restent toujours masqués. Pour définir le vôtre, créez `prive/empreinte.rs` (ignoré par Git) :

```rust
const SEL: [u8; 16] = [/* 16 octets aléatoires */];
const EMPREINTE: [u8; 32] = [/* PBKDF2-HMAC-SHA256 du code, 200 000 tours */];
```

## Licence

© S.BAILLEUL - Dec 2026. Gratuit. Sources distribuées sous licence [GNU GPL v3](LICENSE), sans aucune garantie.
