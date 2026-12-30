<p align="center">
  <img src="assets/deskora-logo.png" alt="Deskora" width="440">
</p>

# Deskora

[![Read in English](https://img.shields.io/badge/Read_in-English-2f6fed?style=for-the-badge)](README.md)

Un viewer VNC nativo per **Windows**, scritto in **Rust**. Interfaccia moderna ed essenziale, connessioni dirette senza account e più spazio al desktop remoto. Rotella regolabile e preset Mac per compensare lo scorrimento lento.

Deskora implementa il protocollo RFB/VNC e funziona senza altri viewer installati. Sul computer remoto deve essere attivo un server VNC compatibile, raggiungibile dalla tua rete o VPN.

## Perché scegliere Deskora

- **Installazione pulita o versione portabile.** Un installer per utente, senza diritti di amministratore, con icona sul desktop facoltativa; oppure un solo `.exe` portabile. Nessun altro client VNC o runtime Python/Node da installare.
- **Connessioni dirette, senza account.** Usa il server VNC che hai già nella tua rete o VPN, senza registrazioni o servizi cloud Deskora.
- **Interfaccia essenziale, in italiano.** Indirizzo, password e Connetti. Impostazioni raccolte in Opzioni e pulsanti chiaramente visibili.
- **Più spazio al desktop remoto.** Schermo intero con barra a scomparsa e tre modalità di visualizzazione, ricordate per la volta dopo: **Riempi**, **Adatta** e **100%**.
- **Una rotella che puoi regolare.** Velocità modificabile durante la sessione e **Preset Mac** dedicato a compensare lo scorrimento troppo lento con Condivisione schermo.
- **Qualità adattabile alla connessione.** **Nitida** non perde alcun dettaglio, **Bilanciata** riduce i dati con differenze quasi invisibili, **Fluida** li riduce al minimo per le reti lente. Le codifiche effettivamente usate dipendono dal server.
- **Immagine fedele a ogni dimensione.** Lo schermo remoto viene ridimensionato dalla scheda grafica senza sfocature e senza perdere le linee sottili; quando le dimensioni coincidono la copia è esatta.
- **Recenti a un clic.** Le ultime cinque connessioni sono in un elenco con indirizzo e porta. Un clic ti collega subito se la password è salvata, altrimenti apre la tendina per inserirla.
- **Password ricordate solo se vuoi, e cifrate.** Attiva **Ricorda password** per salvarla dopo un accesso riuscito. La cifra Windows (DPAPI) per il tuo account: nel file delle preferenze non compare mai in chiaro. Le volte successive ti colleghi senza reinserirla. Per dimenticarla, premi il lucchetto accanto al computer.
- **Controlli utili nella sessione.** Mouse, trascinamento, tastiera Unicode, scorrimento verticale e orizzontale, appunti di testo, sola visione, aggiornamento manuale e Ctrl+Alt+Canc.
- **Aggiornamenti gestiti in background.** La decodifica dello schermo avviene su un thread separato; gli aggiornamenti in attesa vengono accorpati per limitare il lavoro ridondante.
- **Anche connessioni inverse.** La modalità in ascolto riceve una connessione avviata da un server VNC compatibile.

Deskora è pensato per chi ha già un server VNC raggiungibile e cerca un client Windows essenziale per accedere ai propri computer in LAN o VPN.

## Rotella regolabile e preset Mac

Se con Condivisione schermo di macOS devi girare molto la rotella per spostarti di poco, puoi adattare lo scorrimento direttamente da Deskora:

1. Durante la sessione, apri **Opzioni**.
2. Premi **Preset Mac** per impostare la velocità a **20×**.
3. Regola il cursore o il campo numerico da **0,5× a 32×**, fino a trovare il valore adatto.

La regolazione agisce nel viewer: puoi compensare lo scorrimento lento senza modificare le impostazioni del Mac. Il risultato dipende dal server e dall'applicazione remota; il preset non garantisce lo stesso comportamento in tutte le app macOS.

## Avvio rapido

1. Installa con **Deskora-Installer.exe** (o usa **Deskora.exe** portabile) e avvia Deskora.
2. Inserisci il nome o l'indirizzo IP del computer remoto e premi **Continua**, oppure scegli un computer tra i **Recenti**.
3. Nella tendina che si apre inserisci la password VNC, se richiesta, e premi **Connetti**.

La porta iniziale è **5900**, modificabile in **Opzioni**. Puoi usare anche `computer::6000` per una porta precisa oppure `computer:2` per il display 2, relativo alla porta base configurata.

La prima connessione si apre a schermo intero. Le successive si aprono come hai lasciato l'ultima sessione: a schermo intero, ingrandita o in finestra, con la stessa dimensione. **Ctrl+Alt+Maiusc+F** attiva o chiude lo schermo intero. La barra della sessione raccoglie visualizzazione e opzioni; a schermo intero si nasconde dopo qualche secondo e torna fermando il mouse sul segno al centro del bordo superiore.

Con gli appunti condivisi, il testo copiato durante la sessione viene inviato quando torni sullo schermo remoto; quello copiato prima viene inviato solo se premi Ctrl+V. I contenuti contrassegnati come riservati dai gestori di password vengono inviati solo con Ctrl+V.

Gli indirizzi recenti compaiono dopo una connessione riuscita. Preferenze e cronologia si trovano in `%APPDATA%\Deskora\preferences.json`, così la cartella del programma e il desktop restano puliti. Per la modalità portabile crea un `preferences.json` (anche vuoto) accanto a `Deskora.exe`: se è presente, Deskora usa quello. Le password salvate valgono solo per l’account Windows e il PC su cui sono state salvate: spostando la cartella altrove vanno inserite di nuovo. La cifratura non protegge da programmi eseguiti con il tuo stesso account. Se il file è danneggiato, Deskora recupera i valori leggibili e conserva l’originale in `preferences.damaged.json`. I dettagli di un errore fatale si trovano in `crash.log`, nella stessa cartella.

**Opzioni → Connessione in ascolto** riceve sessioni avviate dal server remoto; porta iniziale **5500**. Chi si collega non è identificato, quindi Deskora non gli invia mai una password: il server non deve richiederla per le connessioni in uscita.

## Compatibilità e limiti

- RFB 3.3, 3.7 e 3.8; accesso senza autenticazione, password VNC classica e negoziazione Tight.
- Codifiche Raw, CopyRect, RRE, Hextile, zlib, Tight e ZRLE; cursore remoto e variazioni della risoluzione. Aggiornamenti continui con i server che li offrono (ad esempio TigerVNC).
- Tastiera Unicode e appunti di testo RFB classici Latin-1. Negli appunti i caratteri fuori da Latin-1 diventano `?`.
- **VNC classico non cifra il traffico:** usa una rete fidata o una VPN.
- Nessun trasferimento file, audio, relay cloud o supporto RDP/H.264. La fluidità dipende anche dal server e dalla rete; non sono garantiti 60 fps.
- Il preset Mac regola lo scorrimento; la resa nelle singole applicazioni macOS richiede una verifica sul proprio server.

## Compilare

Servono Rust con supporto all'edizione 2024, toolchain MSVC e Windows SDK (Build Tools di Visual Studio, carico di lavoro C++).

```powershell
cargo build --locked --release
```

Il programma compilato è `target/release/deskora.exe`. Logo e icone sono incorporati nell'eseguibile.

Per creare installer e pacchetto portabile, inclusi gli avvisi delle dipendenze:

```powershell
./scripts/package-windows.ps1
```

Il risultato è `dist/Deskora-Installer.exe` (serve [Inno Setup 6](https://jrsoftware.org/isinfo.php); senza, viene saltato con un avviso) e `dist/Deskora-Windows.zip`. Lo script dell'installer è `installer/deskora.iss`: installa per l'utente corrente in `%LOCALAPPDATA%\Programs\Deskora`, crea il collegamento nel menu Start e, se selezionata la casella, quello sul desktop. Build, pacchetti, preferenze e screenshot locali sono esclusi dal repository. `Cargo.lock` e gli asset necessari sono inclusi.

### Avvisi dell'antivirus durante la compilazione

Ogni compilazione Rust crea eseguibili nuovi e senza firma: `deskora.exe`, i test e i `build_script_build.exe` delle dipendenze. Alcuni antivirus li analizzano uno per uno o li segnalano per il solo comportamento (ad esempio **IDP.Generic** di Norton). Per ridurre gli avvisi:

- durante lo sviluppo usa `cargo check`, che non crea `deskora.exe`;
- evita `cargo clean` se non serve: obbliga a ricreare tutti gli eseguibili delle dipendenze;
- gli strumenti in `examples/` si compilano solo con `--features dev-tools`.

Per chi scarica il programma, la soluzione stabile è firmare `Deskora.exe` e l'installer con un certificato di firma del codice.

## Release automatiche su GitHub

Il workflow [Windows Release](.github/workflows/release.yml) si attiva quando viene pubblicato un tag `v*`. Compila su Windows x64, verifica formattazione, test e Clippy, quindi crea la release con **Deskora-Installer.exe**, **Deskora-Windows.zip**, i relativi checksum SHA-256 e le note generate da GitHub.

Il workflow [Checks](.github/workflows/ci.yml) verifica formattazione, test e Clippy a ogni push su `master` e a ogni pull request.

Per pubblicare una release:

1. aggiorna la versione in `Cargo.toml` ed esegui `cargo check` per aggiornare `Cargo.lock`;
2. fai commit e push;
3. pubblica il tag con la stessa versione, ad esempio per la `0.3.0`:

```powershell
git tag v0.3.0
git push origin v0.3.0
```

Il tag deve corrispondere alla versione in `Cargo.toml`. I tag con un suffisso, come `v0.2.0-rc.1`, vengono pubblicati come pre-release.

Un normale push del codice non crea release. L'esito della compilazione si trova in **Actions → Windows Release**; a completamento riuscito, il pacchetto compare in **Releases**. La visibilità dei download segue quella del repository: in un repository privato possono scaricarli solo gli utenti autorizzati.

## Verificare

```powershell
cargo fmt --check
cargo test --locked
cargo clippy --locked --all-targets --all-features -- -D warnings
cargo build --locked
./scripts/connection-check.ps1
./scripts/connection-check.ps1 -Compact
```

`connection-check.ps1` apre il viewer reale, usa un server RFB locale simulato e salva una schermata in `shots/`. Non richiede un computer remoto.

Per generare schermate senza caricare la cronologia personale:

```powershell
./target/debug/deskora.exe --screenshot shots/home.png
./target/debug/deskora.exe --screenshot-size 420 460 --screenshot shots/compact.png
./target/debug/deskora.exe --show-options --screenshot shots/options.png
./target/debug/deskora.exe --show-help --screenshot shots/help.png
./target/debug/deskora.exe --sample-recents --show-password --screenshot shots/password.png
```

## Struttura

- `src/main.rs`: avvio e finestra; `src/args.rs`: riga di comando.
- `src/app/`: stato dell'applicazione, un file per responsabilità (`connection`, `home`, `desktop`, `scaler`, `session_options`, `remote_input`, `window`, `storage`, `dialogs`, `screenshot`).
- `src/rfb/`: protocollo VNC (`address`, `handshake`, `messages`, `decoder`, `jpeg`, `screen`, `session`, `wire`).
- `src/preferences.rs` e `src/session_window.rs`: preferenze e dimensione della finestra.
- `src/theme.rs` e `src/widgets.rs`: colori, caratteri, controlli animati e icone.
- `src/input.rs`: traduzione di tastiera e rotella.
- `src/platform.rs`: cifratura delle password e servizi di Windows.
- `build.rs`: icona, versione e manifest dell'eseguibile, con `rc.exe` del Windows SDK.
- `assets/`: logo, icona e risorse Windows.
- `installer/deskora.iss`: installer Windows (Inno Setup).
- `scripts/connection-check.ps1`: verifica con un server VNC simulato.
- `examples/remote_profile.rs`: profilazione opzionale (`cargo run --release --features dev-tools --example remote_profile`).
- `examples/decode_benchmark.rs`: velocità di ricezione con un server locale simulato (`cargo run --release --features dev-tools --example decode_benchmark`).
- `THIRD_PARTY_NOTICES.md` e `licenses/`: avvisi e testi delle dipendenze.
