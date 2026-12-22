//! Aide intégrée (touche F1) : des blocs illustrés, mis en page par ihm.rs.
use crate::dessin::Picto;

pub enum Image {
    /// Une vraie icône du programme, la même que dans la barre des tâches (voir res/horlosync.rc).
    Icone(usize),
    Dessin(Picto),
}

pub enum Bloc {
    Titre(&'static str),
    Texte(&'static str),
    /// Image, titre, explication, étiquette à droite.
    Carte(Image, &'static str, &'static str, &'static str),
    /// Trois étapes reliées par des flèches ; la seconde est mise en avant.
    Schema([(Picto, &'static str, &'static str); 3]),
    Ligne(&'static str, &'static str),
    /// La zone de notification de Windows, pendule entourée.
    Barre,
    /// Ce que fait HorloSync selon l'écart.
    Echelle,
}

pub struct Sujet {
    pub groupe: &'static str,
    pub nom: &'static str,
    pub intro: &'static str,
    pub blocs: &'static [Bloc],
}

const Q: &str = "Au quotidien";
const P: &str = "Pour aller plus loin";
/// La page où l'état actuel du PC est mis en évidence.
pub const SUJET_ETAT: usize = 1;

use Bloc::*;
use Image::*;

pub const SUJETS: [Sujet; 9] = [
    Sujet { groupe: Q, nom: "Premiers pas", intro: "HorloSync vérifie l’heure de ce PC et la corrige si besoin. Vous n’avez rien à faire.", blocs: &[
        Titre("Où est la pendule ?"),
        Barre,
        Titre("Comment l’utiliser ?"),
        Carte(Dessin(Picto::SourisGauche), "Clic gauche", "L’essentiel : état, écart, prochaine vérification.", ""),
        Carte(Dessin(Picto::SourisDroite), "Clic droit", "Le menu : synchroniser, réglages, journal, aide.", ""),
        Carte(Dessin(Picto::SourisGauche), "Double-clic", "La fenêtre complète.", ""),
        Titre("Vous ne la voyez pas ?"),
        Texte("Cliquez sur la flèche « ^ », puis faites glisser la pendule vers la barre des tâches. C’est à faire une seule fois."),
        Texte("Fermer cette fenêtre n’arrête pas HorloSync."),
    ] },
    Sujet { groupe: Q, nom: "Comprendre l’état", intro: "La pendule près de l’horloge change selon la situation.", blocs: &[
        Carte(Icone(2), "Le PC est à l’heure", "Vous n’avez rien à faire.", ""),
        Carte(Icone(3), "Vérification ou correction en cours", "Patientez, l’affichage se met à jour tout seul.", ""),
        Carte(Icone(4), "Écart important", "Cliquez sur la pendule, vérifiez l’heure, puis corrigez.", ""),
        Carte(Icone(5), "Aucun serveur ne répond", "Ou le service est arrêté. Voir « En cas de problème ».", ""),
        Titre("Que se passe-t-il selon l’écart ?"),
        Echelle,
        Texte("L’écart compare l’heure du PC à celle du serveur : + le PC avance, − il retarde. Dans un domaine, c’est Windows qui corrige, souvent progressivement."),
    ] },
    Sujet { groupe: Q, nom: "En cas de problème", intro: "Repérez ce que vous voyez, puis suivez le conseil.", blocs: &[
        Carte(Icone(5), "« Aucun serveur ne répond »", "Vérifiez le réseau, puis le port UDP 123 sur le pare-feu. HorloSync réessaie seul après 1, 5, 15, puis toutes les 30 minutes.", ""),
        Carte(Icone(5), "« Service HorloSync arrêté »", "Un administrateur le démarre dans services.msc.", ""),
        Carte(Dessin(Picto::Pile), "L’heure est fausse après chaque arrêt", "La pile de la carte mère est sans doute à remplacer.", ""),
        Carte(Dessin(Picto::Boucle), "L’heure change sans cesse", "Un autre logiciel la règle aussi. Sur une machine virtuelle, regardez les outils VMware.", ""),
        Carte(Dessin(Picto::Globe), "Décalage d’une ou deux heures pile", "Vérifiez le fuseau horaire dans Windows. HorloSync ne le modifie pas.", ""),
    ] },
    Sujet { groupe: Q, nom: "Horloge du bureau", intro: "L’heure et la date en grand, posées sur l’écran.", blocs: &[
        Carte(Dessin(Picto::Horloge), "L’afficher", "Page « Horloge du bureau », ou clic droit sur la pendule.", ""),
        Carte(Dessin(Picto::Pc), "Uniquement sur le bureau", "Les applications passent devant elle.", "Conseillé"),
        Carte(Dessin(Picto::Mur), "Toujours en avant-plan", "Visible par-dessus les applications. Placez-la où elle ne cache rien d’important.", ""),
        Ligne("La déplacer", "Décochez « Verrouiller », faites-la glisser, puis verrouillez-la. Verrouillée, elle laisse passer les clics."),
        Ligne("Opacité", "De 5 à 95 %, pour le texte et le cadre. En dessous de 20 %, elle est difficile à lire."),
        Ligne("Cadre d’isolement", "Un fond derrière le texte, utile sur une image claire ou chargée."),
        Ligne("Personnel", "Chaque utilisateur a ses réglages, sans droits administrateur."),
    ] },
    Sujet { groupe: P, nom: "NTP et port 123", intro: "NTP (Network Time Protocol) met les horloges à l’heure par le réseau.", blocs: &[
        Schema([(Picto::Pc, "Votre PC", "demande l’heure"), (Picto::Mur, "Pare-feu", "UDP 123 ouvert en sortie"), (Picto::Serveur, "Serveur de temps", "répond")]),
        Ligne("Précision", "Quelques millièmes de seconde sur un réseau local : le temps de trajet est déduit."),
        Ligne("D’où vient l’heure", "D’une horloge atomique ou d’un GPS, directement ou par d’autres serveurs."),
        Ligne("Port UDP 123", "S’il est fermé, aucune synchronisation. Seule la sortie est à ouvrir."),
        Ligne("Dans un domaine", "Les PC suivent les contrôleurs de domaine. Seul le contrôleur primaire a besoin de sortir vers Internet."),
        Ligne("Pourquoi c’est important", "Ouverture de session, certificats, journaux et horodatage des documents en dépendent."),
    ] },
    Sujet { groupe: P, nom: "Choisir la source", intro: "Elle se règle dans la page Serveurs.", blocs: &[
        Carte(Dessin(Picto::Boucle), "Automatique", "Dans un domaine, les contrôleurs de domaine. Sinon, les serveurs Internet.", "Conseillé"),
        Carte(Dessin(Picto::Serveur), "Contrôleur de domaine uniquement", "Jamais d’Internet.", ""),
        Carte(Dessin(Picto::Globe), "Serveurs Internet uniquement", "À éviter dans un domaine : au-delà de 5 minutes d’écart avec le contrôleur, Windows refuse l’ouverture de session.", ""),
        Ligne("Ordre d’essai", "Les serveurs Internet sont essayés dans l’ordre de la liste, 6 au plus."),
        Ligne("Choisir une liste", "Le bouton « Choisir dans une liste » propose des serveurs publics à cocher."),
        Ligne("Serveur Google", "Il s’utilise seul : il étale les secondes intercalaires, ce que les autres ne font pas."),
        Ligne("Tester tout", "Interroge chaque serveur sans rien modifier."),
    ] },
    Sujet { groupe: P, nom: "PC du domaine", intro: "HorloSync travaille avec le service de temps Windows, pas contre lui.", blocs: &[
        Schema([(Picto::Pc, "Votre PC", "HorloSync mesure l’écart"), (Picto::Serveur, "Contrôleur de domaine", "donne l’heure"), (Picto::Horloge, "Contrôleur primaire", "référence du domaine")]),
        Ligne("Qui corrige ?", "Windows, à la demande de HorloSync, souvent progressivement. L’écart est remesuré toutes les 30 secondes."),
        Ligne("Service en panne", "HorloSync démarre le service de temps Windows s’il est arrêté. S’il échoue, il corrige lui-même l’heure."),
        Ligne("Sur un contrôleur", "HorloSync ne règle jamais l’heure directement. La source du contrôleur primaire se configure avec w32tm."),
        Ligne("Noms masqués", "Les noms et adresses des contrôleurs ne s’affichent qu’avec le code administrateur, pendant 5 minutes au plus."),
    ] },
    Sujet { groupe: P, nom: "Anti-Quitter", intro: "Cette protection s’active dans Réglages.", blocs: &[
        Carte(Dessin(Picto::Cadenas), "« Quitter » est bloqué", "La commande est grisée dans le menu de la pendule.", ""),
        Carte(Dessin(Picto::Boucle), "L’icône revient toute seule", "Fermée de force, par exemple avec le Gestionnaire des tâches, elle réapparaît en quelques secondes. Le journal garde la trace de chaque relance.", ""),
        Carte(Dessin(Picto::Horloge), "L’heure reste surveillée", "Même sans l’icône : c’est le service qui s’en charge.", ""),
        Ligne("Qui peut l’arrêter ?", "Seul un administrateur peut désactiver la protection ou arrêter le service."),
        Ligne("Démarrer avec Windows", "Lance le service au démarrage du PC, et l’icône à l’ouverture de chaque session."),
    ] },
    Sujet { groupe: P, nom: "Administrateurs", intro: "Emplacements, déploiement et droits.", blocs: &[
        Ligne("Réglages", "HKLM\\SOFTWARE\\HorloSync"),
        Ligne("Par GPO", "Préférences de Registre sur cette clé, prises en compte au redémarrage du service."),
        Ligne("Journal", "C:\\ProgramData\\HorloSync\\journal.csv. 90 jours par défaut, 5 000 lignes au plus. Les échecs identiques qui se suivent sont regroupés."),
        Ligne("Installation silencieuse", "HorloSync-Setup.exe /VERYSILENT /NORESTART"),
        Ligne("Sur un serveur", "Demander une synchronisation est réservé aux administrateurs."),
        Ligne("Confidentialité", "Aucune donnée n’est envoyée : HorloSync ne fait qu’interroger les serveurs de temps."),
        Ligne("Droits", "© S.BAILLEUL - Dec 2026 - Freeware"),
    ] },
];
