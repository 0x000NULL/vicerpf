# vicerpf : un outil de type OpenIV pour les archives RPF9 de GTA VI

[![Latest release](https://img.shields.io/github/v/release/0x000NULL/vicerpf?label=release)](https://github.com/0x000NULL/vicerpf/releases/latest) [![GitHub downloads](https://img.shields.io/github/downloads/0x000NULL/vicerpf/total?label=GitHub%20downloads)](https://github.com/0x000NULL/vicerpf/releases) [![License: MIT](https://img.shields.io/github/license/0x000NULL/vicerpf)](LICENSE)

![Un premier mod dans la fenêtre de vicerpf : une texture remplacée par un PNG, puis Build and install](https://vicehook.com/vicerpf/screenshots/first-mod.gif)

| Un modèle en 3D, avec export glTF | Un fichier de carte en XML, prêt à modifier |
|---|---|
| ![La fenêtre de vicerpf avec un modèle ouvert en 3D](https://vicehook.com/vicerpf/screenshots/window-model.png) | ![La fenêtre de vicerpf avec un fichier de carte ouvert en XML](https://vicehook.com/vicerpf/screenshots/window-xml.png) |

[English](README.md) | **Français** | [中文说明](README.zh-CN.md)

> Cette page traduit le [README anglais](README.md) de vicerpf 0.19.0, du 31 décembre 2026. En cas de différence, c'est
> le texte anglais qui compte. Les pages liées ici sont en anglais. Les boutons de la fenêtre aussi : leur sens est
> donné entre parenthèses.

vicerpf est un outil de type OpenIV pour les archives RPF9 de GTA VI (Xbox Series 1.0.2.1). Il a une fenêtre et un
programme en ligne de commande. Ils servent à extraire, chercher, monter, convertir et reconstruire les fichiers du jeu.
Il déchiffre les tables des archives et les données des fichiers, puis les décompresse. Il parcourt les archives
imbriquées, affiche les entrées par leur nom et écrit des copies modifiées des archives.

Les clés et les tables de chiffrement viennent de ton propre `game_scarlett_master.exe`, au moment où l'outil tourne. Il le
cherche dans les dossiers au-dessus de l'archive, ou tu peux l'indiquer avec `--exe`. Ce dépôt ne contient rien du jeu.

La page du projet, un miroir des versions et la description du format RPF9 sont sur
[vicehook.com/vicerpf](https://vicehook.com/vicerpf/).

## Où le télécharger

Le programme ne vient que de deux endroits : les [versions sur GitHub](https://github.com/0x000NULL/vicerpf/releases) et
le miroir [vicehook.com/vicerpf/releases](https://vicehook.com/vicerpf/releases/). Les deux donnent le SHA-256 de chaque
fichier dans `SHA256SUMS`. Une copie trouvée ailleurs ne vient pas de moi.

Pour ton propre code, il y a aussi le crate Rust `vicerpf-core` sur crates.io et le module Python `vicerpf` sur PyPI.

Certains dépôts GitHub qui apparaissent à côté des vrais outils pour GTA VI ressemblent à des logiciels malveillants. Deux
s'appellent OpenIV et un autre dit être un portage PC. Ils mènent à des installateurs. Ne les lance pas.

## Installer un mod fait par quelqu'un d'autre

Cette partie est pour jouer avec un mod que tu as téléchargé. Il te faut Windows et GTA VI pour Xbox Series (1.0.2.1), et
le jeu doit déjà tourner dans ton launcher : VIctory, larp, darner ou VODKA.

1. Télécharge `vicerpf-v<version>-windows-x64.zip` depuis les
   [versions](https://github.com/0x000NULL/vicerpf/releases). Fais un clic droit dessus, puis clique sur « Extraire
   tout ». Ouvre le dossier obtenu, puis celui qui est dedans.
2. Ferme le jeu. Double-clique sur `vicerpf.exe`. Quand il le demande, choisis le dossier du jeu. C'est celui qui contient
   `game_scarlett_master.exe`. La fenêtre de vicerpf s'ouvre. Tu n'as pas besoin de la liste de noms de fichiers qu'il
   propose de créer.
3. Clique sur « Changes » (Modifications). Quand il demande « Which launcher do you play with? » (Avec quel launcher
   joues-tu ?), clique sur le tien. Pour VODKA, il demande le dossier qui contient `vodka.exe`.
4. S'il signale que le chargeur de mods manque, clique sur « Download the mod loader » (Télécharger le chargeur de mods).
   Le jeu en a besoin pour ouvrir les mods.
5. Clique sur « Install a mod... » (Installer un mod...) et choisis le `.zip` du mod. Ne le décompresse pas. Tu peux aussi
   déposer le zip n'importe où dans la fenêtre.
6. Attends qu'il dise que le mod est installé. S'il dit qu'il n'a pas été installé, la même ligne dit pourquoi et quoi
   faire. Dans ce cas, rien n'a changé dans ton jeu.
7. Lance le jeu dans ton launcher comme d'habitude.

Si le mod a été fait pour une autre version du jeu, la fenêtre te pose d'abord la question. Clique sur « Cancel »
(Annuler) et cherche une version plus récente du mod. S'il n'y en a pas, tu peux cliquer sur « Install it anyway »
(Installer quand même), mais le jeu risque de ne pas démarrer avec.

**Un mod fait pour GTA V :** clique sur « Player », puis sur « Add a GTA V mod... » (Ajouter un mod GTA V), dépose le mod et appuie sur « Add to
GTA VI » (Ajouter à GTA VI). Il accepte les voitures, les vans, les motos, les personnages (peds) et la conduite
(handling). La plupart des cartes téléchargées sont refusées dans cette version. Tout n'est pas repris.
[Le guide](https://vicehook.com/vicerpf/wiki/gta5-window.html) dit ce qui change.

**Pour retirer un mod :** ferme le jeu, clique sur « Changes », puis sur « Uninstall » (Désinstaller) à côté du mod, sous
« Installed mods » (Mods installés). Rien de tout cela ne modifie le dossier de ton jeu. Les mods sont seulement dans le
dossier de mods de ton launcher.

**Après une mise à jour du jeu :** prends d'abord la dernière version de vicerpf. Ouvre-la, clique sur « Changes », puis sur
« Redeploy all » (Tout redéployer). Tes mods sont alors refaits à partir du jeu mis à jour. Si le jeu s'arrête toujours au
démarrage, désinstalle les mods un par un jusqu'à ce qu'il tourne. Le dernier que tu as retiré a besoin d'une nouvelle
version de son auteur.

Si la mise à jour est dans un nouveau dossier et que tu as gardé l'ancien, vicerpf ouvre toujours l'ancien. Ferme vicerpf,
supprime `app.json` et `gui-folder.txt` dans `%LOCALAPPDATA%\vicerpf` et relance-le. Il demande alors le dossier.

Si la page d'un mod dit qu'il a besoin de ViceHook, ou si le téléchargement est un fichier `.asi` ou `.lua`, il n'est pas
pour vicerpf. Suis les étapes de la page du mod.

### La même chose en ligne de commande

Ouvre le dossier de vicerpf, clique sur la barre d'adresse, tape `cmd` et appuie sur Entrée. Mets tes propres dossiers dans
ces commandes. Le dernier est le dossier de mods de ton launcher :

| Launcher | Dossier de mods |
|---|---|
| VIctory | `%LOCALAPPDATA%\victory\mods`, ou `%VICTORY_HOME%\mods` si tu as défini `VICTORY_HOME` |
| larp | `%LOCALAPPDATA%\larp\mods` |
| darner | `%LOCALAPPDATA%\darner\mods`, même si tu as déplacé le dossier de darner |
| VODKA | le dossier `mods` à côté de `vodka.exe` |

Si `DARNER_HOME` est défini dans Windows, vicerpf 0.18.0 et les versions plus anciennes utilisent `%DARNER_HOME%\mods`, et
darner ne charge pas de mods depuis ce dossier. Avec elles, ajoute `--mods "%LOCALAPPDATA%\darner\mods"`. La 0.19.0 et les
versions plus récentes utilisent le bon dossier et te disent quels mods sont encore dans l'ancien. Si `darner.exe` est dans
le dossier `DARNER_HOME` ou dans un de ses sous-dossiers directs, le code de darner charge bien les mods depuis là, et
toutes les versions de vicerpf l'utilisent.

Les commandes données ici sont pour la fenêtre `cmd`. PowerShell ne remplace pas `%LOCALAPPDATA%`. vicerpf 0.18.0 et les
versions plus anciennes créent donc un dossier qui porte ce nom, et la 0.19.0 et les plus récentes s'arrêtent. Dans
PowerShell, écris plutôt `$env:LOCALAPPDATA` et `$env:USERPROFILE`, par exemple `--mods "$env:LOCALAPPDATA\darner\mods"`.

Télécharge le chargeur de mods une seule fois, puis installe le mod. `--yes` télécharge le chargeur sans demander avant :

```
vicerpf mod loader --yes --mods "%LOCALAPPDATA%\larp\mods"
vicerpf mod install "D:\Games\GTA6" "%USERPROFILE%\Downloads\some-mod.zip" --mods "%LOCALAPPDATA%\larp\mods"
```

Celles-ci affichent la liste de tes mods, en retirent un par son nom dans la liste, et les refont tous après une mise à jour
du jeu :

```
vicerpf mod list --mods "%LOCALAPPDATA%\larp\mods"
vicerpf mod uninstall "D:\Games\GTA6" "Some mod" --mods "%LOCALAPPDATA%\larp\mods"
vicerpf mod redeploy "D:\Games\GTA6" --mods "%LOCALAPPDATA%\larp\mods"
```

## Ton premier mod

Cette partie est pour GTA VI pour Xbox Series (1.0.2.1) sous Windows, avec n'importe quelle couche de compatibilité Xbox :
VIctory, darner, larp et leurs forks.

1. Télécharge `vicerpf-v<version>-windows-x64.zip` depuis les
   [versions](https://github.com/0x000NULL/vicerpf/releases) et décompresse-le où tu veux.
2. Double-clique sur `vicerpf.exe`. Quand il le demande, choisis le dossier du jeu. C'est celui qui contient
   `game_scarlett_master.exe`. Il s'en souvient. Clique ensuite en haut sur **Build it and add ViceViewerVI's list** (La
   créer et ajouter la liste de ViceViewerVI), pour que les entrées s'affichent par leur nom. Cette liste se télécharge
   depuis GitHub. Tu ne le fais qu'une fois, et cela a pris environ 5 minutes sur un PC rapide. Tant que les premiers noms
   ne sont pas là, les entrées s'affichent sous forme de codes. La ligne en haut te dit quand ils sont prêts, et
   **Show them** (Les afficher) les met en place. Les étapes suivantes n'ont pas besoin de l'attendre, sauf la recherche de
   l'étape 4.
3. Dans la fenêtre, clique sur « Changes » (Modifications) et choisis le launcher avec lequel tu joues : VIctory, larp,
   darner ou VODKA. Pour VODKA, il demande le dossier qui contient `vodka.exe`. Il se souvient de ton choix. S'il signale
   ensuite que le chargeur de mods manque, clique sur « Download the mod loader » (Télécharger le chargeur de mods). Il
   télécharge le chargeur et le vérifie. Sans `vicerpf_mods.dll` dans le dossier de mods, le jeu n'utilise pas tes mods.
4. Tape `pausemenu_textures` dans le champ de recherche et ouvre le dictionnaire de textures. Clique sur le bouton PNG d'une
   texture pour l'enregistrer.
5. Dessine sur le PNG et garde la même taille. Dépose-le sur l'image de la texture. « Changes » affiche maintenant 1.
6. Donne un nom au mod dans le panneau « Changes » et clique sur « Build and install » (Construire et installer). Il va dans
   le dossier de mods du launcher que tu as choisi. Pour en utiliser un autre, clique sur « Change » (Changer) sous
   « Installed mods » (Mods installés).
7. Lance le jeu avec ta couche comme d'habitude et ouvre le menu pause. Les icônes de sa première page viennent de ce
   dictionnaire. Celle que tu as dessinée s'y affiche donc.

Pour annuler, clique sur « Uninstall » (Désinstaller) à côté du mod dans le panneau « Changes ». Les textes (les libellés
d'une table), les sons (depuis un fichier WAV, Ogg, FLAC ou MP3) et les autres entrées se remplacent de la même façon, et un
fichier `new_<name>.wav` ajoute un son à un pack. Un fichier `.patch.json` ne change qu'une partie d'une entrée. Deux mods
peuvent donc ajouter chacun un élément à une même liste. Les paquets de ragetools, de LML et de forge9 s'installent de la
même façon. [Desktop app](docs/REFERENCE.md#desktop-app) et [Mods](docs/REFERENCE.md#mods) disent ce que chacun accepte.

## Utilisation

```
vicerpf names build D:\Games\GTA6     # une seule fois : relève les noms dans ta copie (environ 9 min sur un PC rapide)
vicerpf names stats D:\Games\GTA6     # combien d'entrées de chaque archive ont un nom
vicerpf names stats D:\Games\GTA6 --unnamed   # archives et types d'entrées, selon les entrées sans nom

vicerpf info  common.rpf
vicerpf ls    levels.rpf -r -l              # -r : dans les archives imbriquées, -l : tailles et stockage
vicerpf cat   common.rpf/data/version.txt
vicerpf cat   --raw appdata0.rpf/092df78629f7833a   # octets stockés, non décodés ; entrées sans nom par leur hash
vicerpf extract data.rpf -o out -r          # -r : le contenu des archives imbriquées au lieu des fichiers .rpf
vicerpf extract common.rpf -p "*.meta"
vicerpf find  D:\Games\GTA6 "*picador*"
vicerpf verify D:\Games\GTA6        # signatures, structure, noms ; --data décode tout, --deep lit tout
```

Un chemin nomme une archive sur le disque, puis les entrées qu'elle contient, à travers les archives imbriquées :
`levels.rpf/levels/americas/vehicles/vehicles_cars_sedan.rpf/stanierg2_roofext_taxi_cv_01.zft`.
L'archive est le plus court début du chemin qui est un fichier. Toutes les formes que le système accepte marchent donc : un
lecteur, un dossier relatif au dossier actuel, `/home/...`, `\\server\share\...`, `\\?\H:\...`. Les entrées extraites vont
à leur propre chemin dans le dossier de sortie.

Tout le reste est dans [docs/REFERENCE.md](docs/REFERENCE.md) : [Noms](docs/REFERENCE.md#names), [Parcourir](docs/REFERENCE.md#browse), [Dans le navigateur](docs/REFERENCE.md#in-the-browser), [Application de bureau](docs/REFERENCE.md#desktop-app), [Convertir](docs/REFERENCE.md#convert), [Plugins](docs/REFERENCE.md#plugins), [Monter](docs/REFERENCE.md#mount), [Chercher et comparer](docs/REFERENCE.md#search-and-compare), [Scripts et agents IA](docs/REFERENCE.md#scripting-and-ai-agents), [Écrire](docs/REFERENCE.md#writing), [Mods](docs/REFERENCE.md#mods), [Vérifier](docs/REFERENCE.md#verify), [Performances](docs/REFERENCE.md#performance), [Tests](docs/REFERENCE.md#testing), [Limites](docs/REFERENCE.md#limits).
Pour les launchers et les sites de mods qui veulent installer des mods vicerpf pour leurs utilisateurs : [docs/LAUNCHERS.md](docs/LAUNCHERS.md). Pour les programmes qui appellent vicerpf (codes de sortie, erreurs, JSON) : [docs/TOOLS.md](docs/TOOLS.md).

- La suite prévue : [ROADMAP.md](ROADMAP.md)

Les limites principales :

- Il est testé sur Xbox Series 1.0.2.1. La version PS5 01.002.001 se lit aussi (archives et textures), mais les mods pour
  PS5 n'ont pas été essayés.
- Le jeu n'accepte les archives reconstruites qu'avec le chargeur de mods, qui désactive sa vérification de signature. Un
  mod dont les changements gardent la taille de chaque entrée est écrit sur place, et la vérification reste active.
- Un objet (`.zdr`) peut revenir depuis un glTF avec n'importe quels triangles, une partie de personnage ou une voiture
  seulement avec les mêmes. Une animation revient avec les mêmes os et le même nombre d'images.

La liste complète est dans [Limits](docs/REFERENCE.md#limits).

## Bibliothèque et Python

`core/` est le crate `vicerpf-core`. Il contient tout ce qui précède, sauf la ligne de commande : ouvrir, décoder, nommer,
vérifier, reconstruire. D'autres outils peuvent donc s'appuyer dessus. Ils n'ont pas à découper eux-mêmes les flux de données
dans les archives.

```rust
use vicerpf_core::{exe::Exe, rpf::Archive};
let exe = Exe::load("game_scarlett_master.exe".as_ref())?;
let a = Archive::open(&exe, "common.rpf".as_ref())?;
let bytes = a.read(&exe, &a.entries[0])?;
```

`py/` est un module Python construit dessus. `pip install vicerpf` l'installe. Pour le compiler toi-même, lance
`maturin build --release -m py/Cargo.toml` :

```python
import vicerpf
a = vicerpf.Archive(r"D:\Games\GTA6\common.rpf")
for e in a.entries():                      # champs : name, hash, type, size, stored, encrypted, archive
    print(e["name"], e["size"])
text = a.read("data/version.txt")          # des octets (bytes)
credits = vicerpf.Archive(r"...\data.rpf").open("data/credits/credits.rpf")
```

## Compiler

```
cargo build --release
```

[docs/FORMAT.md](docs/FORMAT.md) décrit le format. On y trouve chaque type d'entrée, l'adresse dans le jeu du code qui le
gère, et les formats que `convert` lit. Il y a aussi un article sur mon blog :
[Reverse-engineering GTA VI's RPF9 archive format](https://ethanaldrich.org/blog/rpf9-format). `tools/rpfdump` est le mod
VIctory, lancé une seule fois, qui a extrait les tables déchiffrées dont je me suis servi pour le confirmer.

## Aide

Pose ta question sur le [serveur Discord](https://discord.gg/JMUHz5CDF3). Si tu es presque sûr que c'est un bug, ouvre une
[issue](https://github.com/0x000NULL/vicerpf/issues). Pour le chargeur de mods, joins `mods\vicerpf_mods.log`.

Tu veux changer quelque chose ? [CONTRIBUTING.md](CONTRIBUTING.md) donne les étapes. Tu n'as pas besoin du jeu. J'utilise un
agent de programmation IA pour une grande partie de ce projet. Les pull requests faites avec un agent sont acceptées, dis-le
simplement dans la PR.

## Comment il est fait

La plus grande partie de ce code est écrite par un agent de programmation IA. Je fixe les objectifs et les règles, j'écris
moi-même une partie du code et je relis le reste. Je teste les versions dans le jeu avant de les publier.

## Aussi pour GTA VI

- [ViceHook](https://github.com/0x000NULL/vicehook) est un script hook, un chargeur de plugins .asi et un menu de mods
  (ViceMenu) pour le mode histoire de GTA VI sur Xbox Series. Il marche avec n'importe quelle couche de compatibilité Xbox.
  [Page du projet](https://vicehook.com/)
- L'[éditeur de sauvegardes GTA VI](https://vicehook.com/save-editor/) modifie les sauvegardes du mode histoire de GTA VI
  dans ton navigateur. Il n'y a rien à installer ([source](https://github.com/0x000NULL/gta6-save-editor), MIT).
- Descriptions des formats : [archives RPF9](https://vicehook.com/vicerpf/FORMAT.txt.html),
  [NATIVES.txt](https://vicehook.com/NATIVES.txt.html) (les natives et la machine virtuelle de scripts de GTA VI) et
  [fichiers de sauvegarde](https://vicehook.com/save-editor/FORMAT.txt.html)
