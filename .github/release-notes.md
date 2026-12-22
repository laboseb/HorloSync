## HorloSync 1.0.6

Première version publiée.

- Synchronisation de l'heure du PC avec le contrôleur de domaine ou des serveurs NTP Internet.
- Windows 10, 11 et Windows Server 2012 à 2025, 64 bits.
- Écran de démarrage à l'installation, absent en mode silencieux.

**Installer** : lancez `HorloSync-Setup.exe` en administrateur. En silencieux : `HorloSync-Setup.exe /VERYSILENT /NORESTART`.

Le setup n'est pas signé : Windows SmartScreen peut afficher un avertissement. Les empreintes sont dans `SHA256SUMS.txt`.

Cette version est compilée sans code administrateur : les noms des contrôleurs de domaine restent masqués.
