# OffSync

[English](README.md)

OffSync downloadt playlists van YouTube Music en zet ze op een speler zonder internet: een
USB-koptelefoon (zoals een Shokz) of een Garmin-horloge dat muziek afspeelt. Het is een app voor
macOS en Linux, onderdeel van MegaVibe, en niet verbonden aan YouTube of Google.

**Stand:** in ontwikkeling. Er is nog geen uitgave; bouw de app zelf (zie onder).

## Gebruik

1. **Inloggen** (Playlists): er opent een apart YouTube-venster. De login gaat naar de sleutelhanger
   van de computer. macOS kan vragen of OffSync de sleutelhanger mag gebruiken; kies "Sta altijd
   toe". Weigert Google het venster? Gebruik dan in Instellingen de knop om de login uit Chrome over
   te nemen.
2. **Playlists kiezen**: haal ze op, vink aan wat je wilt en kies speler, horloge of beide. Per
   playlist kun je eigen mappen en een eigen bitrate kiezen.
3. **Apparaat koppelen** (Apparaten): sluit het aan en koppel het als speler of als horloge. OffSync
   schrijft alleen naar een gekoppeld apparaat, herkend aan zijn eigen nummer.
4. **Downloaden**, dan het **voorbeeld** bekijken (wat komt erbij, wat gaat eraf), dan
   **synchroniseren**.

Daarna:

- Een gekoppelde USB-speler synct vanzelf als je hem aansluit terwijl OffSync open is, en wordt
  daarna uitgeworpen. Beide kun je uitzetten. Een horloge sync je met de knop.
- Nieuwe nummers worden eens per dag gedownload zolang OffSync open is. Ook dat kan uit.
- Sluit Garmin Express voordat je een horloge synct: maar één programma tegelijk kan erbij.

## Wat OffSync weghaalt en wat niet

- Op een apparaat verwijdert of vervangt OffSync alleen muziek die het er zelf op zette. Andere
  muziek blijft staan, ook als die dezelfde naam heeft als een nummer; dat nummer wordt dan niet
  gekopieerd, en OffSync meldt dat.
- Bij de eerste sync naar een map is er nog geen lijst van wat OffSync daar neerzette. Dan telt een
  bestand als eigen als er een bestand met dezelfde naam in de downloadmap staat. Bekijk dus eerst
  het voorbeeld.
- Er wordt niets weggehaald als een playlist niet helemaal gelezen kan worden, of nog nooit naar deze
  map gedownload is. Een nummer dat nog in de playlist staat blijft, ook als de download weg is.
- Op de computer blijft alles staan, tenzij je in Instellingen kiest om op te ruimen. Dan haalt
  OffSync alleen bestanden weg die het zelf downloadde, niet muziek die al in de map stond of die een
  eerdere versie downloadde.
- Past een playlist niet, dan verandert er niets op het apparaat en zegt OffSync hoeveel er mist.

## Waar staat wat

| Wat | macOS | Linux |
|---|---|---|
| Muziek | `~/Music/OffSync` (Instellingen) | hetzelfde |
| Instellingen (`config.json`) | `~/Library/Application Support/OffSync` | `~/.local/share/offsync` |
| Log | `~/Library/Logs/offsync.log` | `~/.local/share/offsync/offsync.log` |
| Login | Sleutelhanger, `nl.megavibe.offsync` | de sleutelbos van het bureaublad |

Instellingen van het oudere syncscript (`~/.config/shokz-sync/config.json`) worden één keer gelezen
en nooit gewijzigd. Gebruik dat script en OffSync niet tegelijk.

## Bouwen

Nodig: [Rust](https://rustup.rs) en Python 3; op macOS de Xcode Command Line Tools; op Linux een
C-compiler, `make` en de ontwikkelpakketten van WebKitGTK 4.1, librsvg en D-Bus.

```bash
app-tauri/scripts/build-local.sh --native --install   # macOS: voor deze Mac, in ~/Applications
app-tauri/scripts/build-local.sh                      # macOS: app en dmg voor elke Mac; Linux: dist/offsync
```

Een app die al in `~/Applications` staat, gaat eerst naar de prullenmand. De bouw downloadt yt-dlp,
deno en ffmpeg en de broncode van libusb en libmtp, elk met de exacte versie en controlesom uit
`app-tauri/deps.json`. De app is alleen ondertekend voor de Mac die hem bouwde.

## Updates

"Controleer op updates" in Instellingen vernieuwt de downloader (yt-dlp), omdat YouTube vaak
verandert, en zegt of er een nieuwere OffSync is. De andere programma's gaan mee met OffSync zelf.

## Ontwikkelen

[AGENTS.md](AGENTS.md) heeft de werkregels en alle controles, [CHANGELOG.md](CHANGELOG.md) wat er
veranderde. Meld een beveiligingsprobleem zoals in [SECURITY.md](SECURITY.md) staat. Beeldmerk en
iconen: [brand/](brand/README.md).
