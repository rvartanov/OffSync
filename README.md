# OffSync (by MegaVibe)

OffSync (by MegaVibe) ript YouTube-playlists naar muziek en zet die
op een offline speler, zoals een Shokz of Garmin-horloge. De rip
komt in een syncfolder; sync spiegelt per playlist naar mappen op
het apparaat (Garmin: `GARMIN/Music` met een `.m3u8` per playlist).
OffSync is een onafhankelijk hulpmiddel en is niet verbonden aan
YouTube of Google. Mac en Linux, één codebase: Rust + Tauri,
met yt-dlp/deno/ffmpeg/libmtp als gebundelde sidecars per platform.

MediaHuman is niet meer nodig: de app downloadt zelf alleen nieuwe
nummers, hergebruikt bestaande rip-bestanden en verwijdert nummers
die uit een playlist verdwijnen (uit de syncfolder alleen als dat
aan staat; van het apparaat altijd, het is een spiegel).

## App gebruiken

1. **Inloggen** (tab Playlists): opent een YouTube-venster in
   de app; log in met je Google-account. De sessie (cookies) blijft
   alleen in de app-supportmap, met bestandsrechten 0600, nooit in
   deze repo. Blokkeert Google inloggen in een ingebouwd venster,
   gebruik dan **Sessie uit Chrome importeren** in Instellingen.
   Uitloggen kan altijd.
2. **Playlists aanvinken** en per playlist de map op Shokz en/of
   Garmin aangeven.
3. **Apparaten koppelen** (tab Apparaten): aangesloten volumes en
   MTP-apparaten worden gedetecteerd (naam + UUID/serienummer);
   sync gebeurt alleen naar het gekoppelde apparaat.
4. **Syncfolder** instellen in Instellingen (standaard
   `~/Music/OffSync`, bestaande MediaHuman-rip wordt
   hergebruikt).
5. Aansluiten van de Shokz start de sync automatisch, daarna
   ontkoppelt de app hem (auto-eject, uit te zetten).
   **Auto-sync pauzeren** voorkomt dat het script je in de weg zit
   als je zelf iets op het apparaat wilt zetten.
6. Dagelijks controleert de app op nieuwe nummers (uit te zetten);
   **Verversen (rip)** doet het meteen.

Config: `~/.config/shokz-sync/config.json` (zelfde bestand als het
legacy script en de webinterface; bestaande regels, volume en
vlaggen worden overgenomen). Log: `~/Library/Logs/offsync.log`
(macOS) of de app-supportmap (Linux).

## Bouwen

Vereist Rust (rustup) en op macOS Xcode Command Line Tools; op
Linux de Tauri-systeemdependencies (WebKitGTK e.d., zie CI).

    cd app-tauri
    bash scripts/fetch-deps.sh     # sidecars voor dit platform
    cd src-tauri
    cargo build --release          # of: cargo tauri build

`scripts/fetch-deps.sh` haalt yt-dlp, deno en ffmpeg op en bouwt
libusb + libmtp statisch; resultaat in `app-tauri/bin/<arch>/`.
Versies staan in `app-tauri/deps.json`.

GitHub Actions (`.github/workflows/build.yml`) bouwt bij elke push
een universal macOS-app (Apple Silicon + Intel) en Linux
deb/AppImage. De repo is privé; releases komen daaruit.

## Updates

- **yt-dlp**: de app controleert en werkt yt-dlp zelf bij
  (Instellingen → Controleer op updates), naar de app-supportmap;
  de gebundelde versie blijft als terugval. Versies zijn zichtbaar
  in Instellingen.
- **deno/ffmpeg/libmtp**: gebundeld per app-release; nieuwe versie =
  pin in `scripts/fetch-deps.sh`/`deps.json` aanpassen en opnieuw
  bouwen (CI doet dat per release).
- **De app zelf**: updatecontrole tegen de GitHub-repo
  (`rvartanov/offsync`); nieuwe versie installeren uit de release
  daar. Zolang de repo niet bereikbaar is, zegt de app dat eerlijk.

## Legacy

`shokz-sync.py` + `interface.py` (lokale webinterface op poort
8766) blijven in de repo als terugval, met `install.sh` en de
launchd-agents. Zodra OffSync aantoonbaar werkt, kunnen die agents
uit; de config blijft gedeeld.

## Ontwerp

De app volgt het MegaVibe design system (rvartanov/design-system):
tokens en base CSS gevendord in `app-tauri/frontend/ds/`, eigen
OffSync-icoon in `brand/` (zie brand/README.md), tweetalig nl/en,
"OffSync by MegaVibe · Onderdeel van MegaVibe" in de voettekst.
Onderdeel van MegaVibe.

- [AGENTS.md](AGENTS.md): how to work on this repository
- [CHANGELOG.md](CHANGELOG.md): what changed
- [SECURITY.md](SECURITY.md): how to report a security problem
