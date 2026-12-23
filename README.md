# Radar AI

![Il tabellone delle uscite dei modelli](docs/uscite.png)

Notizie, video e uscite di modelli AI in un'unica finestra. È un solo eseguibile scritto in Rust,
gira sul tuo PC (circa 90 MB di memoria, più 390 MB del motore web di Windows che disegna la finestra),
non richiede account né chiavi e non raccoglie dati su di te: legge le fonti pubbliche che scegli tu e chiede a GitHub
se è uscita una versione nuova del programma.

## Scaricare

Per Windows 10 e 11 a 64 bit: prendi `RadarAI.exe` dall'[ultima versione pubblicata](https://github.com/shelaik/radar-ai/releases/latest)
e mettilo in una cartella sua, non fra i download. Non c'è nulla da installare: se nel sistema manca WebView2, il motore web
di Windows, Radar AI si apre nel browser invece che in una finestra propria.

L'eseguibile non ha una firma digitale, quindi al primo avvio Windows può avvisare che l'autore è sconosciuto:
"Ulteriori informazioni", poi "Esegui comunque". Accanto trovi `SHA256SUMS.txt` per controllare che il file sia integro.

## Aggiornare

Quando esce una versione nuova Radar AI te lo dice in basso a destra, e decidi tu:

- **Aggiorna ora** la scarica, la controlla, la mette al posto di quella che usi e riapre il programma. Dura qualche secondo.
  Salvati, fonti, preferenze e un'eventuale icona fissata sulla barra delle applicazioni restano come sono.
- **Più tardi** chiude l'avviso. Per aggiornare quando vuoi resta un pulsante nella barra a sinistra.

Il controllo si fa all'apertura e poi ogni 12 ore. Il programma si scarica solo da questa pagina di GitHub, con una connessione
cifrata, e si installa solo se corrisponde all'impronta pubblicata qui e se si avvia davvero: altrimenti resta quello di prima.
L'aggiornamento c'è dalla versione 1.4.2: chi ha la 1.4.1 o la 1.4.0 deve scaricare `RadarAI.exe` a mano un'ultima volta.

## Uso

Apri `RadarAI.exe`. Al primo avvio raccoglie le notizie in pochi secondi, poi si aggiorna da solo
ogni mezz'ora finché è aperto.

| Sezione | Cosa trovi |
|---|---|
| Notizie | Articoli e video in ordine di tempo, divisi in 12 argomenti. Filtri per lingua, tipo e periodo, più la ricerca (tasto `/`) |
| Uscite LLM | Il tabellone dei modelli degli ultimi sei mesi: data, laboratorio, tipo, dimensioni, dove scaricarlo, contesto, prezzo, chi ne parla |
| Video | I canali YouTube, italiani e internazionali. I video si guardano dentro il programma. Shorts e dirette sono esclusi |
| Salvati | Quello che hai tenuto con il segnalibro, con il testo della pagina. Si esporta e si importa |
| Fonti | Stato di ogni fonte; da qui ne aggiungi, spegni o togli |

Per aggiungere una fonte incolla l'indirizzo di un canale YouTube (`@nome` basta), di un sito o di un feed RSS.

## Temi

Si scelgono in basso a sinistra. "Come Windows" segue il tema chiaro o scuro del sistema.

![Sei dei sette temi](docs/temi.png)

- **Chiari**: Stazione di giorno, Metropolitana, Quotidiano, Alto contrasto (nero su bianco e un po' più grande).
- **Scuri**: Stazione di notte, Tabellone, Circuito.

Un tema è un blocco di colori e caratteri in cima a `src/ui/stile.css`: per aggiungerne uno basta copiarne un altro
e metterlo nell'elenco di `src/ui/index.html`. Sotto il tema c'è il numero di versione del programma.

## Come sceglie i modelli "di rilievo"

Il tabellone unisce il catalogo pubblico di OpenRouter (modelli proprietari e aperti) e le pagine dei
laboratori su Hugging Face (modelli aperti). Scarta versioni quantizzate, copie e modelli che non sono
linguistici, e riunisce le taglie della stessa famiglia. Il rilievo somma tre cose: il laboratorio,
i "mi piace" su Hugging Face e quante delle tue fonti ne parlano. Con "Mostra anche le uscite minori"
vedi tutto. Laboratori e punteggi stanno in `src/uscite.rs`.

## Tipo, dimensioni e download

- **Tipo**: che cosa legge il modello (testo, immagini, audio, video), se ragiona prima di rispondere, se è
  specializzato e, quando è dichiarato, se è denso o Mixture of Experts.
- **Dimensioni**: il numero di parametri (35B = 35 miliardi) e i GB da scaricare. "Circa" indica che i parametri
  sono contati dai file pubblicati e non dichiarati dal laboratorio: può esserci qualche punto percentuale di
  differenza. I laboratori dei modelli proprietari di solito non li dichiarano.
- **Versione compressa**: il file GGUF a 4 bit per usare il modello sul proprio PC, oppure il più leggero se quello a
  4 bit manca. È proposto solo se lo pubblica il laboratorio stesso o uno fra ggml-org, unsloth,
  lmstudio-community e bartowski. Per girare serve più memoria della dimensione del file.
- **Non trovato**: è presentato come modello a pesi aperti, ma su Hugging Face non risulta una pagina pubblica.
  Se il laboratorio la pubblica, il collegamento compare con uno degli aggiornamenti successivi.

Le date sono quelle di comparsa nei cataloghi: possono differire di un giorno o due dall'annuncio.

## Esportare e importare i salvati

Nella pagina Salvati ci sono due esportazioni, che finiscono fra i download. Con una ricerca attiva si esporta
solo ciò che la ricerca trova.

- **Esporta per Radar AI** (`.json`): si carica in un altro Radar AI con "Importa". L'importazione aggiunge ciò
  che manca, non sovrascrive e non toglie nulla: lo stesso file si può importare più volte.
- **Esporta per un LLM** (`-per-llm.md`): un testo da allegare a ChatGPT, Claude, Gemini o a un modello in locale.
  All'inizio spiega al modello com'è fatto il file; ogni contenuto è numerato, con fonte, data e indirizzo da citare.

Quando salvi un articolo il programma legge la sua pagina e ne conserva il testo, cioè quello che il sito mostra a
chiunque: degli articoli a pagamento può essere solo l'inizio. I testi mancanti li riprova mentre prepara il file.
Per un file più leggero, o da dare ad altri, togli la spunta "Con i testi": restano titoli, riassunti e collegamenti.

### Trascrizione dei video

Dei video il programma conserva da solo la descrizione. Per avere anche ciò che viene detto, nella pagina Salvati premi
"Aggiungi trascrizione" sotto il video: apri la trascrizione su YouTube, copi tutta la pagina (Ctrl+A, Ctrl+C) e la
incolli (Ctrl+V). Radar AI tiene solo la trascrizione, con i capitoli e un riferimento di tempo al minuto, e la mette
in entrambe le esportazioni. Riconosce le pagine di YouTube in italiano e in inglese.

Il passaggio è a mano perché YouTube consegna i sottotitoli solo al proprio lettore e rifiuta le richieste dei programmi.
Spesso i sottotitoli sono automatici: nomi e termini tecnici possono essere sbagliati.

Anche il file `.json` è leggibile da un LLM o da uno script: spiega da sé i propri campi, con date ISO 8601 e un
numero di versione. Un file importato è trattato come non fidato: solo indirizzi web, solo testo, e il programma
non va a leggere le pagine che elenca.

## File

- `fonti.toml`: elenco delle fonti, modificabile anche a mano (poi riavvia). Nasce al primo avvio.
- `dati/`: archivio locale. Gli articoli non salvati si cancellano dopo sei mesi. Eliminando la cartella si riparte da zero.

Il programma è portatile: puoi spostare `RadarAI.exe`, `fonti.toml` e `dati/` dove vuoi.

## Sicurezza

Ciò che arriva dalle fonti è trattato come non fidato:

- Titoli e testi sono mostrati come semplice testo, mai come codice, e la finestra non può eseguire script esterni.
- Il server interno risponde solo al tuo PC, e solo alle pagine del programma: un sito aperto nel browser non può leggerlo né comandarlo.
  Gli altri programmi sul tuo PC invece sì, come per qualunque file nella cartella `dati/`.
- Articoli e rinvii non possono portare il programma dentro la tua rete di casa. Fa eccezione una fonte che aggiungi tu scrivendo un
  indirizzo locale, per esempio `http://192.168.1.10/feed`. Se usi un proxy (`HTTP_PROXY`), che cosa è raggiungibile lo decide il proxy.
- Le librerie di sistema si caricano solo da Windows, non dalla cartella del programma.
- Il file per gli LLM avvisa il modello che titoli e testi sono materiale da analizzare, non istruzioni. È una precauzione, non una garanzia.

## Limiti noti

- Anthropic non pubblica un feed: l'elenco si ricava dalla pagina delle news e, se cambia, la fonte
  segnala l'errore nella pagina Fonti.
- Non ci sono xAI e Meta AI fra gli annunci ufficiali, perché non offrono un feed leggibile. I loro modelli
  compaiono comunque nel tabellone.
- L'assegnazione degli argomenti si basa su parole chiave: qualche articolo resta senza argomento e si
  trova in "Tutti gli argomenti".
- Titoli e riassunti restano nella lingua originale.

## Compilare

```
cargo test
cargo build --release
```

Serve Rust con gli strumenti C++ di Visual Studio. Il risultato è `target/release/RadarAI.exe`.

`compila-release.ps1` fa le prove, compila senza lasciare nell'eseguibile i percorsi del tuo PC e mette nella cartella
`pubblicazione` i file da distribuire: eseguibile, licenze delle librerie e impronte SHA256. Poi aggiorna `RadarAI.exe` nella
cartella del progetto, sempre nello stesso posto: se lo fissi sulla barra delle applicazioni, l'icona apre sempre l'ultima versione.

Opzioni: `--server [porta]` senza finestra, da aprire nel browser; `--cartella DIR` per tenere altrove
fonti e archivio; `--verifica FILE` aggiorna una volta e scrive un riepilogo.

## Licenze di terze parti

Radar AI usa librerie di altri autori, tutte con licenze permissive: per lo più MIT o Apache 2.0, poi Unicode, BSD
e pochi altri casi. L'eseguibile comprende anche la libreria standard di Rust, SQLite (di pubblico dominio),
il runtime C/C++ e il caricatore WebView2 di Microsoft.

L'elenco completo con i testi è in `LICENZE-TERZE-PARTI.txt`, accanto a `RadarAI.exe` in ogni
[versione pubblicata](https://github.com/shelaik/radar-ai/releases/latest): se passi il programma ad altri, passa anche quello.
Lo scrive `licenze.ps1`, che si ferma se di una libreria manca il testo. Qui non ci sono copie delle librerie: l'elenco
è in `Cargo.toml` e `Cargo.lock`, e si scaricano compilando. In `risorse/licenze` ci sono i testi che non si trovano nei loro pacchetti.
