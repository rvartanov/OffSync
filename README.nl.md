# OffSync

[English](README.md)

OffSync downloadt playlists van YouTube Music en afleveringen van podcasts, en zet ze op een speler zonder internet: een
USB-koptelefoon (zoals een Shokz) of een Garmin-horloge dat muziek afspeelt. Het is een app voor
macOS en Linux, onderdeel van MegaVibe, en niet verbonden aan YouTube of Google.

**Stand:** beta. Het werkt met de apparaten hierboven, maar er kunnen nog oneffenheden in zitten.

**Eigen verantwoordelijkheid.** OffSync is bedoeld voor muziek waarvan je voor jezelf een kopie mag
bewaren. Volgens de [voorwaarden van YouTube](https://www.youtube.com/t/terms) mag downloaden alleen als YouTube of
de rechthebbende dat toestaat. Of je OffSync voor een playlist mag gebruiken, moet je zelf nagaan.

## Installeren

**macOS 11 of nieuwer:** download `OffSync.dmg` bij
[Releases](https://github.com/rvartanov/OffSync/releases), open het bestand en sleep OffSync naar je map
Apps. OffSync heeft geen ontwikkelaarscertificaat van Apple, dus macOS houdt het de eerste keer tegen.
Open Systeeminstellingen, Privacy en beveiliging, en kies daar "Open toch". Na een nieuwe versie kan macOS
één keer vragen of OffSync de sleutelhanger mag gebruiken; vul het wachtwoord van je Mac in en kies "Sta altijd toe".

**Linux:** bouw de app zelf (zie [Bouwen](#bouwen)).

## Gebruik

1. **Inloggen** (Playlists): er opent een apart YouTube-venster. De login gaat naar de
   sleutelhanger van de computer. Zo hoef je niet elke keer opnieuw in te loggen. macOS kan daarbij
   om je wachtwoord vragen; kies "Sta altijd toe", want met "Sta toe" komt de vraag bij elke start
   terug. OffSync krijgt dat wachtwoord niet te zien. Weigert Google het venster? Gebruik dan in
   Instellingen de knop om de login uit Chrome over te nemen.
2. **Apparaat koppelen** (Instellingen, Apparaten): sluit het aan en koppel het als speler of als horloge. OffSync
   schrijft alleen naar een gekoppeld apparaat, herkend aan zijn eigen nummer. Op een Mac tellen alleen
   externe en verwisselbare schijven mee, nooit een volume van macOS zelf. Elk apparaat heeft een
   eigen bitrate en schakelaars voor "Syncen bij aansluiten" en, bij een speler, "Na de sync
   uitwerpen".
3. **Regel maken** (Playlists): kies een playlist en, als je wilt, een of meer apparaten.
   Zonder apparaat houdt OffSync de playlist bij in zijn map op de computer.
   In plaats van een playlist kun je ook een eigen map kiezen, die dan naar die apparaten gaat. Muziek in
   de mappen daaronder gaat mee. Een map daaronder die op een andere schijf staat gaat niet mee; maak daar
   een eigen regel voor. OffSync leest die map alleen en verandert er niets in. OffSync schat de grootte
   en zegt voor het opslaan of het past. De mappen krijgen de naam
   van de playlist; de map voor alle downloads staat in Instellingen. Op de computer staan de podcasts daar samen in de map
   "Podcasts", elk in een eigen map. Wat een eerdere versie ergens anders zette, verhuist daar vanzelf heen.
4. **Downloaden**, dan **Nu syncen**.

**Podcasts** (eigen tabblad): kies "Podcast toevoegen" en zoek op naam, of plak een RSS-adres of een link van Apple
Podcasts. Kies hoeveel afleveringen je wilt bewaren, van alleen de laatste tot 20, en de apparaten. Je hoeft hiervoor niet in
te loggen. OffSync zoekt in de open lijst van Apple Podcasts; wat alleen bij Spotify staat, zit daar niet in en kun je niet
volgen. Een podcast op YouTube volg je als playlist. Klap "Afleveringen" bij een podcast open om te zien wat er gedownload is en wat niet lukte;
"Shownotes" opent de pagina van de aflevering in je browser.

Daarna:

- Zolang OffSync open is, kijkt het elke 5 minuten naar de playlists, downloadt het nieuwe nummers en
  werkt het aangesloten apparaten bij. Bij Instellingen, Syncen kies je hoe vaak, of zet je het uit.
- Een gekoppelde USB-speler synct als je hem aansluit en wordt daarna uitgeworpen. Bij een horloge
  staat syncen bij aansluiten uit totdat je het aanzet.
- Een nummer gaat naar het apparaat zodra het gedownload is, terwijl de rest nog binnenkomt. Van een podcast gaan de
  afleveringen erop zodra ze allemaal binnen zijn. De speler blijft aangesloten tot alles erop staat en wordt dan uitgeworpen.
- Heb je haast? Kies "Uitwerpen", of bij een horloge "Loskoppelen". Wat er al op staat kun je afspelen, en de rest volgt
  als je het apparaat weer aansluit.
- Muziek en podcasts hebben elk een eigen wachtrij, ook naar een apparaat; daar worden eerst de podcasts weggeschreven en dan de muziek, in één sync.
- Op een apparaat staan alle afleveringen bij elkaar in één map "Podcasts", de nieuwste eerst, met de naam van de podcast in de bestandsnaam. Afleveringen die een eerdere versie
  in een map per podcast zette, verhuizen daarheen bij de volgende sync. Of een speler deze volgorde aanhoudt, hangt van de speler af.
  Bij "Wachtrij" zie je wat bezig is en wat nog wacht. Sluit je een apparaat aan, dan begint OffSync eerst te kijken
  of er iets nieuws is. Zo staat een nieuwe aflevering erop voordat de speler wordt uitgeworpen.
- Heeft een podcast een nieuwe aflevering, dan downloadt OffSync die en wist het daarna de oudste, op de computer en bij
  de volgende sync op de apparaten. Het wist alleen wat het er zelf heeft gezet. Komt de nieuwe niet binnen, dan blijft de oudere
  staan. Is de feed leeg of niet helemaal te lezen, dan wordt er niets gewist.
- Bij elk aangesloten apparaat staat hoe ver het is: bezig met syncen, wachten op iets nieuws, of klaar. Staat er "Klaar", dan staat
  alles erop en kun je het uitwerpen.
- "Eigen naam" bij een apparaat (Instellingen, Apparaten) is de naam die OffSync laat zien. Op het apparaat zelf verandert er niets.
- Geef je een regel een andere playlist of haal je er een apparaat af, dan vraagt OffSync wat er met de
  oude bestanden moet gebeuren: wissen of laten staan. Het wist alleen wat het er zelf heeft gezet.
- Nummers downloaden naast elkaar, vijf tegelijk. Met "Downloads tegelijk" bij Instellingen, Syncen kies je 1 tot 10. Bij veel
  tegelijk kan YouTube je tijdelijk afremmen of blokkeren.
- Nieuwe downloads krijgen de vierkante albumhoes, de albumartiest, het jaar en het tracknummer, als YouTube Music die
  heeft. Een videoclip heeft geen album en krijgt ze dus niet. Nummers
  zonder hoes die OffSync al op de computer heeft, krijgen er stukje bij beetje een. Wat op een apparaat staat, blijft zoals het is.
- "Automatisch syncen pauzeren" stopt alles wat OffSync vanzelf doet, ook downloaden. De knoppen
  blijven werken.
- Bij elke regel staat hoeveel nummers er gedownload zijn en hoeveel er op elk apparaat staan, met een balk
  als OffSync ermee bezig is.
- Verander je de bitrate van een apparaat, dan vraagt OffSync of het de muziek die er al staat moet
  omzetten, of alleen nieuwe nummers.
- Een eigen map wordt ook gevolgd: wat je erbij zet gaat mee met de volgende sync, en wat je eruit haalt
  gaat van het apparaat, maar alleen als OffSync het daar had gezet. Is de map leeg, weg of niet helemaal
  te lezen, dan wordt er niets verwijderd.
- Een regel die nu niet kan werken blijft staan en zegt waarom: de playlist is leeg, weg of niet
  helemaal te lezen, je bent uitgelogd, het apparaat is vol, of de map is van het apparaat verdwenen. Dan wordt er niets
  verwijderd. Probeer het opnieuw, wijzig de regel of verwijder hem.
- Klap bij een regel "Nummers" open om de hele playlist te zien, met erbij wat nog niet gedownload is. Wat niet lukte staat bovenaan.
- Lukt het downloaden van een nummer niet, dan probeert OffSync het drie keer. Daarna staat het nummer bij de
  regel, met de reden en de knop "Nummers opnieuw proberen". OffSync blijft het ook zelf proberen: elk uur, of een keer
  per dag als YouTube zegt dat het nummer niet beschikbaar is.
- "OffSync starten als ik inlog" (Instellingen) staat uit totdat je het aanzet. OffSync start dan zonder
  venster en toont een icoon in de menubalk of het systeemvak. Dat zegt wat er gebeurt, opent het
  venster, pauzeert het automatisch syncen en stopt OffSync. Het icoon zegt ook wanneer je ergens naar
  moet kijken: op macOS met een "!". Het venster sluiten stopt OffSync dan niet. Geen icoon, zoals op
  sommige Linux-bureaubladen? Start OffSync nog een keer om het venster te openen;
  "OffSync stoppen" staat ook in Instellingen.
- De ruimte op een aangesloten apparaat blijft kloppen, ook als je er zelf iets op verandert. Op een Mac
  houdt muziek die je in de Finder weggooit zijn ruimte bezet tot je de prullenmand leegt. Een apparaat
  dat niet is aangesloten staat alleen bij Instellingen, Apparaten, met wat er het laatst is gezien. "Vernieuwen"
  kijkt daar opnieuw.
- "Uitwerpen" (Instellingen, Apparaten, en onderaan de andere pagina's) maakt een speler los. Loopt er nog een sync, dan vraagt OffSync of je wilt
  doorgaan of eerst wilt stoppen. Bij een horloge staat er "Loskoppelen": het nummer van dit moment gaat er nog op, en daarna
  laat OffSync het horloge met rust tot je het weer aansluit of zelf een sync start.
- Verwijder je een regel samen met de downloads, dan gaat de map op de computer ook weg, behalve als er nog iets anders in staat.
- Een Garmin-horloge laat zijn muziek alleen zien als de USB-modus op MTP staat: op het horloge bij
  Instellingen, Systeem, soms onder Geavanceerd. OffSync zegt het als het een Garmin in een andere
  modus ziet.
- Sluit Garmin Express, OpenMTP en dergelijke voordat je een horloge synct: maar één programma tegelijk
  kan erbij.

## Tussen Apple Music en YouTube Music

Op een Mac houdt OffSync op het tabblad SongShift een playlist van de ene muziekdienst gelijk op de andere. Dat gaat
via de Muziek-app van de Mac. Voor nummers die niet in je bibliotheek staan, log je daar in bij Apple Music. Op Linux werkt dit deel niet; dat staat er dan ook.

1. **Regel maken:** kies de playlist die leidend is en de playlist die volgt, of laat OffSync een nieuwe
   maken (op YouTube alleen voor jou zichtbaar). macOS vraagt één keer of OffSync de Muziek-app mag gebruiken.
2. **Klaar.** OffSync zoekt elk nummer op titel, artiest en lengte en voegt het toe. Daarna volgt het
   vanzelf, elke 5 minuten of zo vaak als jij koos, zolang de Muziek-app open is: OffSync start die app niet uit zichzelf.
   "Automatisch syncen pauzeren" stopt dit ook.
3. **Wat niet lukte** staat in de regel zelf, met een oplossing: neem wat er wel gevonden is,
   zoek zelf, of sla het nummer over. Bij "Alle nummers" zie je wat er gekozen is en kun je dat wijzigen.

- Kleine verschillen maken niet uit: gastartiesten, "remastered" of "radio edit", accenten, haakjes,
  spelling, een ander schrift of een andere lengte van hetzelfde nummer. Is er alleen
  een andere opname van dezelfde artiest, zoals een live-versie, dan neemt OffSync die en staat dat in de
  regel, zodat je het kunt wijzigen. Een karaokeversie, een cover of een nummer van iemand anders gaat
  alleen mee als jij het kiest.
- Een nummer dat al in de tweede playlist staat, komt er niet nog een keer bij.
- Een regel gaat één kant op. Nummers die uit de eerste playlist verdwijnen, blijven in de tweede staan,
  tenzij je weghalen voor die regel aanzet. Dan haalt OffSync alleen nummers weg die het zelf toevoegde.
- Verdwijnen de meeste van die nummers in één keer uit de eerste playlist, dan vraagt OffSync het eerst.
- Nam OffSync eerst iets mee dat er dicht bij zat, zoals een andere lengte uit je bibliotheek, en vindt het later bij Apple Music het
  nummer zelf, dan komt dat ervoor in de plaats. Het eerste gaat er pas uit als het andere er staat, en alleen als OffSync het toevoegde.
- Klassieke muziek: dezelfde componist is niet genoeg, ook de uitvoerenden moeten dezelfde zijn.
- De regel laat zien wat hij doet en hoe ver hij is. "Nu bijwerken" gaat voor wat OffSync uit zichzelf doet, en wacht op zijn beurt
  als een andere regel die jij startte nog bezig is.
- Vervang je een treffer, dan haalt OffSync het nummer dat het eerder toevoegde weer uit de playlist.
- Nummers die je zelf uit de tweede playlist haalt, zet OffSync niet terug.
- Is een playlist leeg, weg of niet helemaal te lezen, of ben je uitgelogd, dan verandert er niets en
  zegt de regel waarom.
- De Muziek-app kan alleen nummers toevoegen die al in je bibliotheek staan. Log je in bij Apple Music (bij
  SongShift), dan zoekt OffSync ook in alles wat Apple in jouw land heeft en voegt het toe via
  de website. Je hebt een abonnement nodig, en in de Muziek-app moet "Synchroniseer bibliotheek" aanstaan. Het nummer
  staat iets later op je Mac. Dit is geen officiële koppeling: Apple biedt die niet gratis aan en de voorwaarden staan dit
  misschien niet toe, dus je kiest er zelf voor. Werkt het niet meer, dan gaan nummers uit je bibliotheek nog gewoon door.
- Zo log je het makkelijkst in bij Apple Music: open music.apple.com in Chrome, log daar in met je passkey of wachtwoord, en kies
  bij SongShift "Login uit Chrome overnemen". In het venster van OffSync zelf kan alleen een wachtwoord, en daar
  vraagt Apple soms om je account te ontgrendelen. Zet vanaf macOS 27 eerst "Google Chrome" aan bij OffSync in
  Systeeminstellingen, Privacy en beveiliging, Bestanden en mappen: macOS houdt Chrome dicht voor andere apps en vraagt niets.
- Deze route zoekt de playlist op naam. Hebben twee playlists dezelfde naam, dan voegt OffSync daar niets toe en zegt dat. Dat geldt
  ook als er op internet andere nummers in staan dan in de Muziek-app, bijvoorbeeld bij een ander Apple-account.

## Wat OffSync weghaalt en wat niet

- Op een apparaat verwijdert of vervangt OffSync alleen muziek die het er zelf op zette. Andere
  muziek blijft staan, ook als die dezelfde naam heeft als een nummer; dat nummer wordt dan niet
  gekopieerd, en OffSync meldt dat.
- Wat al op het apparaat stond voor de eerste sync is niet van OffSync, hoe het ook heet. Dat geldt
  ook voor muziek van een eerdere installatie: na een schone installatie blijft die staan, en het
  logboek zegt om hoeveel bestanden het gaat. Ook de
  eerste sync van een regel naar een map die OffSync eerder vulde, bijvoorbeeld met een oudere versie,
  haalt niets weg.
- Met Wijzigen geef je een regel later meer apparaten, of haal je er een af. OffSync downloadt dan
  niets opnieuw en verwijdert alleen iets als jij dat kiest. De volgende sync vult een nieuw apparaat.
- Verwijder je een regel, dan blijven alle bestanden staan, tenzij je aanvinkt dat OffSync ook zijn
  eigen bestanden op het apparaat of zijn eigen downloads verwijdert.
- Er wordt niets weggehaald als een playlist niet helemaal gelezen kan worden, of nog nooit naar deze
  map gedownload is. Een nummer dat nog in de playlist staat blijft, ook als de download weg is.
- Op de computer blijft alles staan, tenzij "Downloadmap schoon houden" aan staat. Dan beheert OffSync
  de mappen van je playlists in `~/Music/OffSync` helemaal zelf: muziek die niet (meer) in de playlist staat, wordt
  meteen gewist, niet via de prullenmand, ook als je die er zelf in zette. Bewaar daar dus niets wat je nergens
  anders hebt. In een downloadmap die je ergens anders koos, of een map die twee regels delen, wist
  OffSync alleen wat het zelf downloadde.
- Past een playlist niet, dan verandert er niets op het apparaat en zegt OffSync hoeveel er mist.

## Waar staat wat

| Wat | macOS | Linux |
|---|---|---|
| Muziek | `~/Music/OffSync` (Instellingen) | hetzelfde |
| Instellingen (`config.json`) | `~/Library/Application Support/OffSync` | `~/.local/share/offsync` |
| Nummers van regels tussen diensten | `links.json` in dezelfde map | hetzelfde |
| Log | `~/Library/Logs/offsync.log` | `~/.local/share/offsync/offsync.log` |
| Starten bij inloggen | `~/Library/LaunchAgents/nl.megavibe.offsync.start.plist` | `~/.config/autostart/offsync.desktop` |
| Login | Sleutelhanger, `nl.megavibe.offsync` | de sleutelbos van het bureaublad |

Het bestand voor starten bij inloggen is er alleen zolang die schakelaar aan staat. Verwijder je de app,
dan ruimt het bestand op macOS zichzelf op als je weer inlogt; op Linux doet het dan niets meer en kun
je het weggooien. Verplaats je de app, zet de schakelaar dan
opnieuw aan.

Instellingen van het oudere syncscript (`~/.config/shokz-sync/config.json`) worden één keer gelezen
en nooit gewijzigd. Gebruik dat script en OffSync niet tegelijk.

Instellingen van voor de syncregels worden vanzelf regels, één per playlist en apparaat. Het oude
bestand blijft ernaast staan als `config.before-rules.json`.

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

## Updates

Een keer per dag kijkt OffSync of er een nieuwe versie is, en zegt dat bovenaan de pagina. Bij Instellingen, Updates kun je
dat uitzetten, en met "Controleren op updates" kijkt het meteen. Er wordt niets geïnstalleerd tot je "Bijwerken" kiest.
Wat er nieuw is in een versie klap je daar ook uit, voor de versie die je hebt en voor de versie die je kunt krijgen.

"Bijwerken" vernieuwt alles. De downloader (yt-dlp) gaat apart, omdat YouTube vaak
verandert. Op een Mac wordt een nieuwere OffSync gedownload en gecontroleerd. Die komt in de plaats van deze zodra er niets meer
loopt, en start dan opnieuw. De andere programma's, zoals ffmpeg, gaan daarmee mee. Daarna kan macOS een keer vragen om het
wachtwoord van je sleutelhanger. Een app die je zonder certificaat bouwde, en OffSync op Linux, zeggen
alleen dat er een nieuwe versie is.

## Ontwikkelen

[AGENTS.md](AGENTS.md) heeft de werkregels en alle controles, [CHANGELOG.md](CHANGELOG.md) wat er
veranderde. Ideeën en problemen zijn welkom als issue. Meld een beveiligingsprobleem zoals in [SECURITY.md](SECURITY.md) staat. Beeldmerk en
iconen: [brand/](brand/README.md).

## Licentie

[MIT](LICENSE). De programma's die met OffSync meekomen hebben hun eigen licentie:
[THIRD-PARTY.md](THIRD-PARTY.md).
