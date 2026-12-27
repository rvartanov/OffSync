# Handleiding van OffSync

[English](guide.md) · [Terug naar het begin](../README.nl.md)

Alles wat OffSync doet, uitgebreid. De eerste stappen staan in de [README](../README.nl.md#eerste-stappen).

- [Apparaten](#apparaten)
- [Playlists en mappen](#playlists-en-mappen)
- [Podcasts](#podcasts)
- [Syncen](#syncen)
- [Tussen Apple Music en YouTube Music](#tussen-apple-music-en-youtube-music)
- [Wat OffSync weghaalt en wat niet](#wat-offsync-weghaalt-en-wat-niet)
- [Waar staat wat](#waar-staat-wat)
- [Updates](#updates)

## Apparaten

OffSync schrijft alleen naar een gekoppeld apparaat, herkend aan zijn eigen nummer (Instellingen, Apparaten). Op een Mac tellen alleen
externe en verwisselbare schijven mee, nooit een volume van macOS zelf. Elk apparaat heeft een
eigen bitrate en bestandssoort, en schakelaars voor "Syncen bij aansluiten" en, bij een speler, "Na de sync uitwerpen".

### Shokz en andere spelers met een USB-schijf

<p align="center"><img src="images/nl/player.webp" width="760" alt="Een Shokz bij Instellingen, Apparaten"></p>

- Sluit de koptelefoon aan met zijn eigen oplaadkabel of houder. Een OpenSwim Pro verschijnt als de schijf `SWIM PRO`.
- Elke playlist krijgt een eigen map op de schijf, en alle podcasts staan samen in de map "Podcasts".
- In welke volgorde er wordt afgespeeld, bepaalt de speler. Volgens Shokz volgt een OpenSwim Pro niet altijd de namen van de bestanden en
  [kies je de volgorde in de Shokz-app](https://shokz.com/blogs/news/openswim-pro-mp3-storage).
- Gebruik bij het zwemmen de mp3-stand: bluetooth werkt onder water nauwelijks.
- Nummers gaan erop als M4A (AAC). Uit een eigen map kan OffSync ook mp3, AAC, FLAC en WAV kopiëren; andere soorten zet het eerst om naar M4A. Met een
  bitrate lager dan "zoals gedownload" zet het ook grotere bestanden om naar M4A.
- Speelt je speler geen M4A af? Kies dan bij Instellingen, Apparaten de bestandssoort "MP3". OffSync maakt dan bij het kopiëren van elk nummer een
  mp3; bestanden die al mp3 zijn, gaan erop zoals ze zijn. Je downloads blijven M4A.
- Mp3 heeft een hogere bitrate nodig dan M4A om even goed te klinken. Met de bitrate op 320 wordt een gewone download een mp3 van 192 kbps, een
  download van hoge kwaliteit 256 kbps en spraak 128 kbps. Mp3 neemt dus meer ruimte in en de eerste sync duurt langer.
- Verander je de bestandssoort, dan vervangt de volgende sync de muziek die OffSync op het apparaat zette, nummer voor nummer. Lukt het
  omzetten van een nummer niet, dan blijft het oude staan. Je eigen bestanden blijven ook staan.

### Garmin en andere horloges via MTP

<p align="center"><img src="images/nl/watch.webp" width="760" alt="Een Garmin-horloge bij Instellingen, Apparaten"></p>

- Een Garmin-horloge laat zijn muziek alleen zien als de USB-modus op MTP staat: op het horloge bij
  Instellingen, Systeem, soms onder Geavanceerd. OffSync zegt het als het een Garmin in een andere
  modus ziet.
- Sluit Garmin Express, OpenMTP en dergelijke voordat je een horloge synct: maar één programma tegelijk
  kan erbij.
- De muziek gaat naar de muziekmap van het horloge, met een map en een playlist per regel. Die playlist kies je op het horloge.
- Sluit één MTP-apparaat tegelijk aan. Ziet OffSync er twee, dan schrijft het niets weg.
- Een ander horloge kan werken als het via MTP aansluit en een map "Music" heeft. Dat is niet geprobeerd.
- Een horloge krijgt zijn muziek via de kabel. OffSync stuurt geen muziek via wifi of bluetooth.

### Voor elk apparaat

- Een gekoppelde USB-speler synct als je hem aansluit en wordt daarna uitgeworpen. Bij een horloge
  staat syncen bij aansluiten uit totdat je het aanzet.
- Bij elk aangesloten apparaat staat hoe ver het is: bezig met syncen, wachten op iets nieuws, of klaar. Staat er "Klaar", dan staat
  alles erop en kun je het uitwerpen.
- "Uitwerpen" (Instellingen, Apparaten, en onderaan de andere pagina's) maakt een speler los. Loopt er nog een sync, dan vraagt OffSync of je wilt
  doorgaan of eerst wilt stoppen. Bij een horloge staat er "Loskoppelen": het nummer van dit moment gaat er nog op, en daarna
  laat OffSync het horloge met rust tot je het weer aansluit of zelf een sync start.
- De ruimte op een aangesloten apparaat blijft kloppen, ook als je er zelf iets op verandert. Op een Mac
  houdt muziek die je in de Finder weggooit zijn ruimte bezet tot je de prullenmand leegt. Een apparaat
  dat niet is aangesloten staat alleen bij Instellingen, Apparaten, met wat er het laatst is gezien. "Vernieuwen"
  kijkt daar opnieuw.
- Verander je de bitrate van een apparaat, dan vraagt OffSync of het de muziek die er al staat moet
  omzetten, of alleen nieuwe nummers.
- "Eigen naam" bij een apparaat (Instellingen, Apparaten) is de naam die OffSync laat zien. Op het apparaat zelf verandert er niets.

## Playlists en mappen

- Een regel zegt welke playlist naar welke apparaten gaat. Zonder apparaat houdt OffSync de playlist bij in zijn map op de computer.
- In plaats van een playlist kun je ook een eigen map kiezen, die dan naar die apparaten gaat. Muziek in
  de mappen daaronder gaat mee. Een map daaronder die op een andere schijf staat gaat niet mee; maak daar
  een eigen regel voor. OffSync leest die map alleen en verandert er niets in.
- OffSync schat de grootte en zegt voor het opslaan of het past. De mappen krijgen de naam
  van de playlist; de map voor alle downloads staat in Instellingen.
- Bij elke regel staat hoeveel nummers er gedownload zijn en hoeveel er op elk apparaat staan, met een balk
  als OffSync ermee bezig is.
- Klap bij een regel "Nummers" open om de hele playlist te zien, met erbij wat nog niet gedownload is. Wat niet lukte staat bovenaan.
- Geef je een regel een andere playlist of haal je er een apparaat af, dan vraagt OffSync wat er met de
  oude bestanden moet gebeuren: wissen of laten staan. Het wist alleen wat het er zelf heeft gezet.
- Een eigen map wordt ook gevolgd: wat je erbij zet gaat mee met de volgende sync, en wat je eruit haalt
  gaat van het apparaat, maar alleen als OffSync het daar had gezet. Is de map leeg, weg of niet helemaal
  te lezen, dan wordt er niets verwijderd.
- Een regel die nu niet kan werken blijft staan en zegt waarom: de playlist is leeg, weg of niet
  helemaal te lezen, je bent uitgelogd, het apparaat is vol, of de map is van het apparaat verdwenen. Dan wordt er niets
  verwijderd. Probeer het opnieuw, wijzig de regel of verwijder hem.
- Lukt het downloaden van een nummer niet, dan probeert OffSync het drie keer. Daarna staat het nummer bij de
  regel, met de reden en de knop "Nummers opnieuw proberen". OffSync blijft het ook zelf proberen: elk uur, of een keer
  per dag als YouTube zegt dat het nummer niet beschikbaar is.
- Nummers downloaden naast elkaar, vijf tegelijk. Met "Downloads tegelijk" bij Instellingen, Syncen kies je 1 tot 10. Bij veel
  tegelijk kan YouTube je tijdelijk afremmen of blokkeren.
- Nieuwe downloads krijgen de vierkante albumhoes, de albumartiest, het jaar en het tracknummer, als YouTube Music die
  heeft. Een videoclip heeft geen album en krijgt ze dus niet. Nummers
  zonder hoes die OffSync al op de computer heeft, krijgen er stukje bij beetje een. Wat op een apparaat staat, blijft zoals het is.
- Verwijder je een regel samen met de downloads, dan gaat de map op de computer ook weg, behalve als er nog iets anders in staat.

## Podcasts

<p align="center"><img src="images/nl/podcasts.webp" width="760" alt="Twee podcasts met hun afleveringen"></p>

Kies bij Podcasts voor "Podcast toevoegen" en zoek op naam, of plak een RSS-adres of een link van Apple
Podcasts. Kies hoeveel afleveringen je wilt bewaren, van alleen de laatste tot 20, en de apparaten. Je hoeft hiervoor niet in
te loggen. OffSync zoekt in de open lijst van Apple Podcasts; wat alleen bij Spotify staat, zit daar niet in en kun je niet
volgen. Een podcast op YouTube volg je als playlist. Klap "Afleveringen" bij een podcast open om te zien wat er gedownload is en wat niet lukte;
"Shownotes" opent de pagina van de aflevering in je browser.

- Op de computer staan de podcasts samen in de map "Podcasts" in de downloadmap, elk in een eigen map. Wat een eerdere versie ergens anders zette, verhuist
  daar vanzelf heen.
- Op een apparaat staan alle afleveringen bij elkaar in één map "Podcasts", de nieuwste eerst, met de naam van de podcast in de bestandsnaam. Afleveringen die een eerdere versie
  in een map per podcast zette, verhuizen daarheen bij de volgende sync. Of een speler deze volgorde aanhoudt, hangt van de speler af.
  Bij "Wachtrij" zie je wat bezig is en wat nog wacht. Sluit je een apparaat aan, dan begint OffSync eerst te kijken
  of er iets nieuws is. Zo staat een nieuwe aflevering erop voordat de speler wordt uitgeworpen.
- Heeft een podcast een nieuwe aflevering, dan downloadt OffSync die en wist het daarna de oudste, op de computer en bij
  de volgende sync op de apparaten. Het wist alleen wat het er zelf heeft gezet. Komt de nieuwe niet binnen, dan blijft de oudere
  staan. Is de feed leeg of niet helemaal te lezen, dan wordt er niets gewist.

## Syncen

<p align="center"><img src="images/nl/queue.webp" width="760" alt="De wachtrij, terwijl er nummers binnenkomen en naar een apparaat gaan"></p>

- Zolang OffSync open is, kijkt het elke 5 minuten naar de playlists, downloadt het nieuwe nummers en
  werkt het aangesloten apparaten bij. Bij Instellingen, Syncen kies je hoe vaak, of zet je het uit.
- Een nummer gaat naar het apparaat zodra het gedownload is, terwijl de rest nog binnenkomt. Van een podcast gaan de
  afleveringen erop zodra ze allemaal binnen zijn. De speler blijft aangesloten tot alles erop staat en wordt dan uitgeworpen.
- Heb je haast? Kies "Uitwerpen", of bij een horloge "Loskoppelen". Wat er al op staat kun je afspelen, en de rest volgt
  als je het apparaat weer aansluit.
- Muziek en podcasts hebben elk een eigen wachtrij, ook naar een apparaat; daar worden eerst de podcasts weggeschreven en dan de muziek, in één sync.
- "Automatisch syncen pauzeren" stopt alles wat OffSync vanzelf doet, ook downloaden. De knoppen
  blijven werken.
- "OffSync starten als ik inlog" (Instellingen) staat uit totdat je het aanzet. OffSync start dan zonder
  venster en toont een icoon in de menubalk of het systeemvak. Dat zegt wat er gebeurt, opent het
  venster, pauzeert het automatisch syncen en stopt OffSync. Het icoon zegt ook wanneer je ergens naar
  moet kijken: op macOS met een "!". Het venster sluiten stopt OffSync dan niet. Geen icoon, zoals op
  sommige Linux-bureaubladen? Start OffSync nog een keer om het venster te openen;
  "OffSync stoppen" staat ook in Instellingen.

## Tussen Apple Music en YouTube Music

<p align="center"><img src="images/nl/songshift.webp" width="760" alt="SongShift met twee regels"></p>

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

## Updates

Een keer per dag kijkt OffSync of er een nieuwe versie is, en zegt dat bovenaan de pagina. Bij Instellingen, Updates kun je
dat uitzetten, en met "Controleren op updates" kijkt het meteen. Er wordt niets geïnstalleerd tot je "Bijwerken" kiest.
Wat er nieuw is in een versie klap je daar ook uit, voor de versie die je hebt en voor de versie die je kunt krijgen.

"Bijwerken" vernieuwt alles. De downloader (yt-dlp) gaat apart, omdat YouTube vaak
verandert. Op een Mac wordt een nieuwere OffSync gedownload en gecontroleerd. Die komt in de plaats van deze zodra er niets meer
loopt, en start dan opnieuw. De andere programma's, zoals ffmpeg, gaan daarmee mee. Daarna kan macOS een keer vragen om het
wachtwoord van je sleutelhanger. Een app die je zonder certificaat bouwde, en OffSync op Linux, zeggen
alleen dat er een nieuwe versie is.
