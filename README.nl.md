<p align="center"><img src="brand/icons/offsync-128.png" width="96" alt=""></p>

# OffSync

[English](README.md) · [Handleiding](docs/guide.nl.md) · [Downloaden](https://github.com/rvartanov/OffSync/releases) · [Wat is er nieuw (Engels)](CHANGELOG.md)

**Je playlists van YouTube Music en je podcasts op een speler die geen telefoon en geen internet nodig heeft.** In het zwembad met een
Shokz OpenSwim, hardlopend met alleen je horloge, of waar dan ook met een speler die als USB-schijf aansluit. Maak één keer een regel,
zoals "deze playlist gaat naar mijn koptelefoon". Daarna werkt OffSync het apparaat bij zodra je het aansluit.

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/nl/playlists-dark.webp">
    <img src="docs/images/nl/playlists.webp" width="760" alt="OffSync met twee regels: een playlist voor het zwembad op een Shokz, en een voor het hardlopen op een Garmin-horloge en de Shokz. Beide apparaten zijn aangesloten en klaar.">
  </picture>
</p>

OffSync is een app voor macOS en Linux, onderdeel van MegaVibe, en niet verbonden aan YouTube, Google, Apple, Shokz of Garmin.

**Stand:** in gebruik met een Shokz OpenSwim Pro en een Garmin-horloge, andere apparaten zijn nog niet geprobeerd.

**Eigen verantwoordelijkheid.** OffSync is bedoeld voor muziek waarvan je voor jezelf een kopie mag
bewaren. Volgens de [voorwaarden van YouTube](https://www.youtube.com/t/terms) mag downloaden alleen als YouTube of
de rechthebbende dat toestaat. Of je OffSync voor een playlist mag gebruiken, moet je zelf nagaan.

## Wat het doet

- **Muziek:** volgt playlists van YouTube Music, en mappen met je eigen muziek.
- **Podcasts:** haalt de nieuwste afleveringen op en ruimt de oude op.
- **Meer apparaten:** één playlist kan naar je koptelefoon en je horloge, elk met een eigen kwaliteit.
- **Niet dubbel wachten:** een nummer gaat naar het apparaat zodra het gedownload is. Haast? Koppel halverwege los, de rest volgt de volgende keer.
- **Voorzichtig:** op een apparaat haalt het alleen weg wat het er zelf op zette.
- **SongShift** (Mac): houdt een playlist gelijk tussen YouTube Music en Apple Music.

## Welke apparaten werken

Een apparaat heeft een eigen geheugen voor muziek nodig, en sluit op een van deze twee manieren aan op de computer:

| | USB-schijf | MTP |
|---|---|---|
| **Zo herken je het** | Het verschijnt als schijf, zoals `SWIM PRO` | Het verschijnt op een Mac niet als schijf |
| **Voorbeelden** | Shokz OpenSwim en OpenSwim Pro, mp3-spelers en andere koptelefoons met geheugen | Garmin-horloges die muziek afspelen |
| **Waar de muziek komt** | Een map per playlist | De muziekmap van het horloge, met een playlist die je op het horloge kiest |
| **Als het klaar is** | OffSync werpt het vanzelf uit | Het mag van de kabel |

**Zwemmen.** Bluetooth werkt onder water nauwelijks, dus aan je telefoon heb je daar niets. Een koptelefoon zoals de Shokz OpenSwim speelt uit zijn
eigen geheugen, en dat vult OffSync. Zet een OpenSwim Pro op de mp3-stand voordat je begint.

**M4A of mp3.** OffSync schrijft nummers weg als M4A (AAC). Niet elke speler kan dat afspelen. Kies dan bij het apparaat de bestandssoort MP3; OffSync maakt er bij het kopiëren mp3 van.

| Apparaat | Past het? |
|---|---|
| Shokz OpenSwim Pro | Ja, in gebruik met OffSync. Shokz [noemt M4A](https://shokz.com/pages/openswimpro-support). |
| Shokz OpenSwim (de eerste) | Niet geprobeerd. Hij sluit aan als schijf; Shokz [noemt AAC](https://uk.shokz.com/pages/openswim-faq) maar niet M4A. Speelt hij een nummer niet af, kies dan MP3 bij het apparaat. |
| Garmin-horloge met muziek | Ja, in gebruik met OffSync. Zet de USB-modus op MTP. |
| Andere mp3-spelers en koptelefoons met een USB-schijf | Ja, met M4A of mp3. Niet stuk voor stuk geprobeerd. |
| Andere horloges met offline muziek | Niet geprobeerd. Het kan werken als het horloge als schijf aansluit, of via MTP met een map "Music". [Suunto](https://www.suunto.com/Support/Product-support/suunto_run/suunto_run/widgets/media-player/) noemt AAC, maar niet M4A. |
| Spelers die alleen mp3 afspelen, zoals horloges van [COROS](https://support.coros.com/hc/en-us/articles/4406180772244-Playing-Music-from-Your-COROS-Watch) en sommige van [Amazfit](https://support.amazfit.com/us/amazfit_stratos/docs/EFfodXOgAodQC9xfqQ4cTAGFnOb) | Niet geprobeerd. Kies de bestandssoort MP3 bij het apparaat. Het horloge of de speler moet aansluiten als schijf, of via MTP met een map "Music". |
| Koptelefoons met alleen bluetooth, zoals de Shokz OpenRun | Nee. Die hebben geen geheugen voor muziek. |

[Meer over apparaten](docs/guide.nl.md#apparaten)

## Installeren

**macOS 11 of nieuwer:** download `OffSync.dmg` bij
[Releases](https://github.com/rvartanov/OffSync/releases), open het bestand en sleep OffSync naar je map
Apps. OffSync heeft geen ontwikkelaarscertificaat van Apple, dus macOS houdt het de eerste keer tegen.
Open Systeeminstellingen, Privacy en beveiliging, en kies daar "Open toch". Na een nieuwe versie kan macOS
één keer vragen of OffSync de sleutelhanger mag gebruiken; vul het wachtwoord van je Mac in en kies "Sta altijd toe".

**Linux:** bouw de app zelf (zie [Bouwen](#bouwen)).

## Eerste stappen

### 1. Inloggen bij YouTube

Kies bij **Playlists** voor "Inloggen". Er opent een apart YouTube-venster. OffSync bewaart de login in de sleutelhanger van de
computer, zodat je niet elke keer opnieuw hoeft in te loggen. macOS kan daarbij om je wachtwoord vragen; kies "Sta altijd toe",
want met "Sta toe" komt de vraag bij elke start terug. OffSync krijgt dat wachtwoord niet te zien. Weigert Google het venster? Gebruik dan
in Instellingen de knop om de login uit Chrome over te nemen. Voor podcasts hoef je niet in te loggen.

### 2. Je koptelefoon, speler of horloge koppelen

Sluit het aan met de kabel en open **Instellingen, Apparaten**. Kies "Koppelen als speler" voor een USB-schijf, of "Koppelen als horloge" voor een
Garmin. Geef het een eigen naam, zoals "Zwemmen". Vanaf dan synct het als je het aansluit; bij een horloge zet je dat zelf aan.

<p align="center"><img src="docs/images/nl/player.webp" width="760" alt="Instellingen, Apparaten: een Shokz als USB-speler, met eigen naam, bitrate, ruimte en de knop Uitwerpen"></p>

Een Garmin-horloge laat zijn muziek alleen via MTP zien. Zet op het horloge de USB-modus op MTP (Instellingen, Systeem, soms onder
Geavanceerd) en sluit Garmin Express.

<p align="center"><img src="docs/images/nl/watch.webp" width="760" alt="Instellingen, Apparaten: een Garmin-horloge, met de knop Loskoppelen"></p>

### 3. Een regel maken

Kies bij **Playlists** voor "Regel maken". Kies een playlist, of een map met je eigen muziek, en de apparaten waar die heen gaat. OffSync zegt voor het
opslaan of het past. Zonder apparaat blijft de muziek alleen op de computer.

<p align="center"><img src="docs/images/nl/rule.webp" width="760" alt="Een regel maken: er is een playlist gekozen met twee apparaten, en OffSync zegt hoeveel ruimte er op elk overblijft"></p>

### 4. Downloaden en syncen

Kies **Downloaden** en dan **Nu syncen**. Zolang OffSync open is, gaat dat daarna vanzelf, elke 5 minuten. Bij **Wachtrij** zie je wat
bezig is en wat nog wacht. Staat er "Klaar" bij je apparaat, dan staat alles erop.

<p align="center"><img src="docs/images/nl/queue.webp" width="760" alt="De wachtrij: er worden nummers en een aflevering gedownload, terwijl er een nummer naar de Shokz gaat"></p>

### Podcasts

Kies bij **Podcasts** voor "Podcast toevoegen", zoek op naam en kies hoeveel afleveringen je wilt bewaren. Ze gaan mee in dezelfde sync als je muziek.

<p align="center"><img src="docs/images/nl/podcasts.webp" width="760" alt="Twee podcasts met hun afleveringen, op een Shokz en een Garmin-horloge"></p>

### SongShift: tussen YouTube Music en Apple Music

Op een Mac houdt SongShift een playlist van de ene dienst gelijk op de andere. Wat het niet kan vinden staat in de regel, met een oplossing.

<p align="center"><img src="docs/images/nl/songshift.webp" width="760" alt="SongShift met twee regels; een nummer is niet gevonden en OffSync biedt een live-versie aan"></p>

**Lees verder** in de [handleiding](docs/guide.nl.md): [apparaten](docs/guide.nl.md#apparaten), [playlists](docs/guide.nl.md#playlists-en-mappen),
[podcasts](docs/guide.nl.md#podcasts), [syncen](docs/guide.nl.md#syncen), [SongShift](docs/guide.nl.md#tussen-apple-music-en-youtube-music),
[wat OffSync weghaalt](docs/guide.nl.md#wat-offsync-weghaalt-en-wat-niet) en [updates](docs/guide.nl.md#updates). Korte antwoorden staan in de app bij
Instellingen, Veelgestelde vragen.

## Bouwen

Nodig: [Rust](https://rustup.rs) en Python 3; op macOS de Xcode Command Line Tools; op Linux een
C-compiler, `make` en de ontwikkelpakketten van WebKitGTK 4.1, librsvg en D-Bus. Voor
het icoon in het systeemvak is `libayatana-appindicator3` nodig als OffSync draait; zonder werkt de rest.

```bash
app-tauri/scripts/make-signing-key.sh                 # macOS, eenmalig: vaste handtekening; de sleutelhanger vraagt nog wel één keer per nieuwe versie
app-tauri/scripts/build-local.sh --native --install   # macOS: voor deze Mac, in ~/Applications
app-tauri/scripts/build-local.sh                      # macOS: app en dmg voor elke Mac; Linux: dist/offsync
```

Een app die al in `~/Applications` staat, gaat eerst naar de prullenmand. De bouw downloadt yt-dlp,
deno en ffmpeg en de broncode van libusb en libmtp, elk met de exacte versie en controlesom uit
`app-tauri/deps.json`. De app is alleen ondertekend voor de Mac die hem bouwde.

## Ontwikkelen

[AGENTS.md](AGENTS.md) heeft de werkregels en alle controles, [CHANGELOG.md](CHANGELOG.md) wat er
veranderde. Ideeën en problemen zijn welkom als issue. Meld een beveiligingsprobleem zoals in [SECURITY.md](SECURITY.md) staat. Beeldmerk en
iconen: [brand/](brand/README.md).

De afbeeldingen hier tonen het echte scherm van de app met verzonnen playlists, nummers en podcasts. `app-tauri/ui-tests/screenshots.js` maakt ze opnieuw.

## Licentie

[MIT](LICENSE). De programma's die met OffSync meekomen hebben hun eigen licentie:
[THIRD-PARTY.md](THIRD-PARTY.md).
