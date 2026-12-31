# OR Mobile Camera : guide d'utilisation

[English](guide.md)

## Démarrer

1. Installez le plugin dans OpenRecord et activez-le.
2. Dans Production, choisissez **Ajouter une source > Plugin**, puis **OR Mobile
   Camera**. Un code apparaît dans la source.
3. Mettez le téléphone sur le même Wi-Fi, ou la même box, que l'ordinateur.
4. Scannez le code avec l'appareil photo du téléphone et ouvrez le lien, dans
   Safari sur iPhone ou dans Chrome sur Android.
5. Le navigateur affiche un avertissement. [Passez-le](#lavertissement-du-navigateur).
6. Appuyez sur **Démarrer** et autorisez la caméra.

Gardez la page ouverte et au premier plan. Elle garde l'écran allumé quand le
navigateur le permet ; sinon elle le dit : désactivez le verrouillage automatique
du téléphone.

La première fois, le système de l'ordinateur peut demander si le plugin a le
droit de recevoir des connexions. Sous Windows, autorisez les **réseaux privés**.
Sans cela, le téléphone attend une page qui n'arrive jamais.

## L'avertissement du navigateur

Un navigateur ne donne la caméra qu'à une page reçue en https, et https demande
un certificat. Votre ordinateur a une adresse locale et aucun nom sur internet :
personne ne peut se porter garant de lui. Le plugin fabrique donc son propre
certificat sur votre ordinateur, et le navigateur dit qu'il ne le connaît pas.

**iPhone (Safari)** : *Cette connexion n'est pas privée* > **Afficher les
détails** > **visiter ce site web** > **Visiter le site web**.

**Android (Chrome)** : *Votre connexion n'est pas privée* > **Paramètres
avancés** > **Continuer vers le site 192.168… (dangereux)**.

Les mots changent un peu selon la version. Avant de continuer, vérifiez que
l'adresse est celle écrite sur la carte dans OpenRecord.

Le certificat est conservé : le téléphone retrouve le même la fois suivante. Le
navigateur décide tout de même combien de temps il se souvient de votre choix :
l'avertissement peut revenir après quelques jours, ou quand l'ordinateur change
d'adresse.

## Sur le téléphone

| Bouton | |
|---|---|
| Démarrer, Arrêter | allume et éteint la caméra |
| Retourner | l'autre caméra |
| Microphone | affiché quand **Son du téléphone** est activé : allume et coupe le son |

En bas de l'image se trouvent la taille, le nombre d'images envoyées par seconde
et le délai : de la caméra jusqu'à l'image prête sur votre ordinateur. Le temps
qu'OpenRecord met ensuite à l'afficher n'est pas compté.

## Réglages de la source

| Réglage | |
|---|---|
| Caméra | arrière ou avant. Le bouton Retourner la change aussi : le dernier des deux compte |
| Résolution | 640 x 360, 1280 x 720 ou 1920 x 1080. Un téléphone qui a moins donne moins |
| Images par seconde | 15, 24, 30 ou 60. Beaucoup de téléphones donnent 30 quand il fait sombre, ou avec la caméra avant |
| Rotation, Miroir | pour un téléphone couché ou à l'envers |
| Qualité | la quantité de données envoyée pour chaque image |
| Vidéo envoyée en | H.264 demande un navigateur qui sait l'encoder, et Windows sur l'ordinateur. Sinon des images JPEG sont envoyées, qui occupent davantage le réseau |
| Son du téléphone | désactivé au départ. Ajoutez le plugin comme entrée dans le routage audio d'OpenRecord pour l'entendre |
| Quand le téléphone part | le code, la dernière image, ou rien |
| Adresse de cet ordinateur | laissez Automatique, sauf si le téléphone est sur un autre des réseaux listés |

Plusieurs sources peuvent afficher le plugin : elles montrent le même téléphone,
et les réglages de la dernière source réglée sont utilisés.

Le code montre l'adresse locale de votre ordinateur. Si vous diffusez, scannez-le
avant de passer en direct, et choisissez ce qui s'affiche quand le téléphone part.

## Un téléphone, un code

Un code sert une fois. Le téléphone qui l'a utilisé peut revenir, après une
coupure ou quand sa page est rechargée, jusqu'à la fermeture d'OpenRecord. Quand
un autre téléphone scanne le nouveau code, il prend la place du premier.

## Avec un câble USB

Le plugin a besoin d'un réseau entre le téléphone et l'ordinateur, et un câble
peut en être un. Aucune de ces méthodes n'a été essayée avec un vrai téléphone.

- **Android, avec adb** (si vous avez les outils de Google et le débogage USB
  activé) : choisissez l'adresse **Câble USB, Android (adb)**, lisez le port sur la
  carte (47811 le plus souvent), lancez `adb reverse tcp:47811 tcp:47811`, puis
  scannez le code.
- **Android, partage de connexion par USB**, et **iPhone, Partage de connexion par
  USB** : le téléphone fait du câble un réseau. L'ordinateur a alors une adresse de
  plus : choisissez-la dans **Adresse de cet ordinateur** et scannez le code.
  L'ordinateur peut utiliser les données mobiles du téléphone pendant ce temps.

Un câble sans rien de tout cela ne donne rien à une page web : il faut pour cela
une application sur le téléphone.

## Quand cela ne marche pas

| | |
|---|---|
| La page ne s'ouvre jamais | les deux sont-ils sur le même réseau ? Un Wi-Fi invité sépare souvent les appareils. Autorisez le plugin dans le pare-feu, réseaux privés. Un VPN sur le téléphone ou l'ordinateur peut gêner |
| La carte montre une mauvaise adresse | choisissez la bonne dans **Adresse de cet ordinateur** |
| *Ce navigateur ne peut pas ouvrir la caméra* | le lien s'est ouvert dans une autre application : ouvrez-le dans Safari ou Chrome |
| *La caméra est bloquée* | autorisez la caméra pour la page dans les réglages du navigateur |
| *Scannez à nouveau le code* | le code a servi, ou OpenRecord a redémarré |
| L'image saccade | baissez la résolution ou la qualité, rapprochez-vous de la box, préférez le Wi-Fi 5 GHz |
