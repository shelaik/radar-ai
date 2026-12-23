//! La trascrizione di un video, riconosciuta nel testo che si copia dalla pagina di YouTube.
//!
//! YouTube dà i sottotitoli solo al proprio lettore: qui non si scarica nulla. Chi usa il programma apre
//! la trascrizione, copia tutta la pagina e la incolla; il resto della pagina viene scartato.

use crate::argomenti;
use regex::Regex;
use std::sync::LazyLock;

/// Bastano per una decina di ore di parlato.
pub const MASSIMO: usize = 600_000;
/// Un riferimento di tempo ogni tanto basta a ritrovare il punto; uno per riga raddoppierebbe i token.
const OGNI: u32 = 60;

pub struct Trascrizione {
    pub testo: String,
    pub secondi: u32,
    pub parole: usize,
}

enum Pezzo {
    Capitolo(String),
    Battuta(u32, String),
}

pub fn riconosci(copiato: &str) -> Option<Trascrizione> {
    let righe: Vec<&str> = copiato.lines().map(|r| r.trim_matches(|c: char| c.is_whitespace() || c == '\u{feff}' || c == '\u{200b}')).filter(|r| !r.is_empty()).collect();
    let pezzi = con_durata(&righe).or_else(|| senza_durata(&righe))?;
    componi(&pezzi)
}

/// "1:04resto" → 64 e "resto".
fn tempo(riga: &str) -> Option<(u32, &str)> {
    static TEMPO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"^(?:(\d{1,2}):)?(\d{1,2}):([0-5]\d)").unwrap());
    let c = TEMPO.captures(riga)?;
    let n = |i: usize| c.get(i).map_or(0, |m| m.as_str().parse::<u32>().unwrap_or(0));
    Some((n(1) * 3600 + n(2) * 60 + n(3), &riga[c[0].len()..]))
}

/// Accanto al tempo YouTube mette, per chi usa un lettore di schermo, la durata per esteso, attaccata al
/// testo: "1:041 minuto e 4 secondisoftware". La tolgo parola per parola, partendo dal tempo già noto:
/// cercarla a occhio mangerebbe lettere di "secondsso" o "orastarting".
fn dopo_durata(resto: &str, secondi: u32) -> Option<&str> {
    let parti = [
        (secondi / 3600, [("ora", "ore"), ("hour", "hours")]),
        (secondi / 60 % 60, [("minuto", "minuti"), ("minute", "minutes")]),
        (secondi % 60, [("secondo", "secondi"), ("second", "seconds")]),
    ];
    let mut r = resto.trim_start();
    let mut prima = true;
    for (i, (n, nomi)) in parti.iter().enumerate() {
        if *n == 0 && !(secondi == 0 && i == 2) {
            continue;
        }
        if !prima {
            r = r.trim_start_matches(',').trim_start();
            r = r.strip_prefix("e ").or_else(|| r.strip_prefix("and ")).unwrap_or(r).trim_start();
        }
        prima = false;
        r = r.strip_prefix(n.to_string().as_str())?.trim_start();
        r = nomi.iter().find_map(|(uno, tanti)| r.strip_prefix(if *n == 1 { uno } else { tanti }))?;
    }
    Some(r.trim_start())
}

fn capitolo(riga: &str) -> Option<&str> {
    let (numero, titolo) = riga.strip_prefix("Capitolo ").or_else(|| riga.strip_prefix("Chapter "))?.split_once(':')?;
    (!numero.is_empty() && numero.bytes().all(|b| b.is_ascii_digit())).then(|| titolo.trim())
}

/// Una battuta con la durata per esteso, sulla stessa riga o su quelle dopo, secondo il browser.
/// Restituisce anche la prima riga ancora da leggere.
fn battuta<'a>(righe: &[&'a str], i: usize) -> Option<(u32, &'a str, usize)> {
    let (t, resto) = tempo(righe[i])?;
    let (mut testo, mut j) = match resto.trim() {
        "" => (dopo_durata(righe.get(i + 1)?, t)?, i + 2),
        r => (dopo_durata(r, t)?, i + 1),
    };
    if testo.is_empty() {
        if let Some(r) = righe.get(j).filter(|r| tempo(r).is_none() && capitolo(r).is_none()) {
            (testo, j) = (r, j + 1);
        }
    }
    Some((t, testo, j))
}

/// La pagina di oggi: le durate per esteso ci sono solo nella trascrizione, quindi il resto non si confonde.
fn con_durata(righe: &[&str]) -> Option<Vec<Pezzo>> {
    let mut pezzi = Vec::new();
    // Righe fra due battute: capitoli, o il seguito di un sottotitolo andato a capo.
    let mut in_attesa: Vec<&str> = Vec::new();
    let (mut i, mut ultimo) = (0, 0);
    while i < righe.len() {
        let Some((t, testo, dopo)) = battuta(righe, i) else {
            if !pezzi.is_empty() || capitolo(righe[i]).is_some() {
                in_attesa.push(righe[i]);
            }
            i += 1;
            continue;
        };
        // La stessa trascrizione incollata due volte ricomincia da capo.
        if t + OGNI < ultimo {
            break;
        }
        for r in in_attesa.drain(..) {
            match (capitolo(r), pezzi.last_mut()) {
                (Some(titolo), _) => pezzi.push(Pezzo::Capitolo(titolo.to_owned())),
                (None, Some(Pezzo::Battuta(_, detto))) => *detto = format!("{detto} {r}"),
                _ => {}
            }
        }
        pezzi.push(Pezzo::Battuta(t, testo.to_owned()));
        (i, ultimo) = (dopo, t);
    }
    (!pezzi.is_empty()).then_some(pezzi)
}

/// La versione precedente della pagina: solo tempo e testo. Qui bisogna distinguere la trascrizione dai
/// capitoli elencati nella descrizione e dalle durate dei video consigliati.
fn senza_durata(righe: &[&str]) -> Option<Vec<Pezzo>> {
    let mut serie: Vec<Vec<(u32, String)>> = Vec::new();
    for r in righe {
        if let Some((t, resto)) = tempo(r) {
            let segue = serie.last().and_then(|s| s.last()).is_some_and(|(u, _)| *u <= t);
            if !segue {
                serie.push(Vec::new());
            }
            serie.last_mut()?.push((t, resto.trim().to_owned()));
        } else if let Some((_, detto)) = serie.last_mut().and_then(|s| s.last_mut()) {
            if !detto.is_empty() {
                detto.push(' ');
            }
            detto.push_str(r);
        }
    }
    let mut migliore = serie.into_iter().max_by_key(Vec::len)?;
    // In coda può essersi agganciata la durata di un video consigliato.
    while migliore.len() > 1 && migliore[migliore.len() - 1].0 - migliore[migliore.len() - 2].0 > 2 * OGNI {
        migliore.pop();
    }
    let durata = migliore.last()?.0 - migliore.first()?.0;
    let lettere: usize = migliore.iter().map(|(_, d)| d.len()).sum();
    // Chi parla dice almeno qualche lettera al secondo, e una battuta dura pochi secondi: un indice no.
    let parlato = migliore.len() >= 5 && durata as usize <= migliore.len() * 30 && lettere >= durata as usize * 2;
    if !parlato {
        return None;
    }
    // L'ultima battuta si porta dietro il resto della pagina: ne tengo quanto dura una battuta normale.
    let tipica = migliore.iter().rev().skip(1).map(|(_, d)| d.len()).max().unwrap_or(0);
    if let Some((_, ultima)) = migliore.last_mut() {
        *ultima = argomenti::primi(ultima, tipica).to_owned();
    }
    Some(migliore.into_iter().map(|(t, d)| Pezzo::Battuta(t, d)).collect())
}

/// Un paragrafo al minuto, con davanti il punto del video.
fn componi(pezzi: &[Pezzo]) -> Option<Trascrizione> {
    let mut blocchi: Vec<String> = Vec::new();
    let mut inizio: Option<u32> = None;
    let (mut secondi, mut parole) = (0, 0);
    for p in pezzi {
        match p {
            Pezzo::Capitolo(titolo) => {
                blocchi.push(format!("## {titolo}"));
                inizio = None;
            }
            Pezzo::Battuta(t, detto) => {
                secondi = *t;
                if detto.is_empty() {
                    continue;
                }
                parole += detto.split_whitespace().count();
                match (inizio, blocchi.last_mut()) {
                    (Some(da), Some(b)) if *t < da + OGNI => *b = format!("{b} {detto}"),
                    _ => {
                        blocchi.push(format!("[{}] {detto}", orario(*t)));
                        inizio = Some(*t);
                    }
                }
            }
        }
    }
    let testo = argomenti::primi(&blocchi.join("\n\n"), MASSIMO).to_owned();
    (parole > 0).then_some(Trascrizione { testo, secondi, parole })
}

fn orario(t: u32) -> String {
    if t >= 3600 { format!("{}:{:02}:{:02}", t / 3600, t / 60 % 60, t % 60) } else { format!("{}:{:02}", t / 60, t % 60) }
}

#[cfg(test)]
mod test {
    use super::*;

    const DOPO: &str = "\r\n\r\n48:31\r\nNovità\r\nTech Lead di Meta: come decidere cosa costruire\r\nBeyond Coding\r\n1 h fa\r\n\r\n39:32\r\nAndrej Karpathy";

    #[test]
    fn pagina_copiata_per_intero() {
        let pagina = format!(
            "Cerca\r\nAccedi\r\n0:00 Introduzione\r\n0:48 Presentazione\r\n1:45 Il grafico\r\n1:00:00 La fine\r\nCommenti\r\n0:48 che risata\r\nTrascrizione\r\n\r\n\
             Capitolo 1: Cold open\r\n0:000 secondiNow we have companies\r\n0:011 secondoso fast\r\n0:3838 secondie Skydive actors\r\nCapitolo 2: Chi è: Jared\r\n\
             0:4848 secondiYeah, we have Jared.\r\n1:041 minuto e 4 secondisoftware company.\r\n2:002 minutiin due\r\n1:00:001 orastarting a company\r\n1:00:091 ora e 9 secondihave notes\r\n\
             2:01:012 ore, 1 minuto e 1 secondoops\r\n2:08:362 ore, 8 minuti e 36 secondi[music]{DOPO}"
        );
        let t = riconosci(&pagina).unwrap();
        assert_eq!(
            t.testo,
            "## Cold open\n\n[0:00] Now we have companies so fast e Skydive actors\n\n## Chi è: Jared\n\n[0:48] Yeah, we have Jared. software company.\n\n\
             [2:00] in due\n\n[1:00:00] starting a company have notes\n\n[2:01:01] ops\n\n[2:08:36] [music]"
        );
        assert_eq!((t.secondi, t.parole), (2 * 3600 + 8 * 60 + 36, 24));
    }

    #[test]
    fn inglese_a_capo_e_ripetuta() {
        let una = "Chapter 1: Intro\n0:000 secondsRaga, sta roba\n0:011 secondso good\n1:001 minuteAnd I\nmentioned it\n1:081 minute, 8 secondsDGX1\n1:01:011 hour, 1 minute, 1 secondend\n";
        let attesa = "## Intro\n\n[0:00] Raga, sta roba so good\n\n[1:00] And I mentioned it DGX1\n\n[1:01:01] end";
        assert_eq!(riconosci(una).unwrap().testo, attesa);
        assert_eq!(riconosci(&format!("{una}{una}")).unwrap().testo, attesa);
        // Un browser può mettere tempo, durata e testo su righe diverse.
        let righe = "0:00\n0 secondi\nCiao a tutti\n0:07\n7 secondi\noggi parliamo\n0:15\n\t15 secondi\n\ndi modelli\n13:12\nNovità";
        assert_eq!(riconosci(righe).unwrap().testo, "[0:00] Ciao a tutti oggi parliamo di modelli");
    }

    #[test]
    fn pagina_di_vecchio_tipo() {
        let battute: String = (0..40).map(|i| format!("{}:{:02}\nqueste sono le parole numero {i}\n", i * 4 / 60, i * 4 % 60)).collect();
        let t = riconosci(&format!("0:00 Intro\n5:00 Fine\nTrascrizione\n{battute}48:31\nNovità\nUn altro video\n39:32\nAndrej")).unwrap();
        assert!(t.testo.starts_with("[0:00] queste sono le parole numero 0 queste"), "{}", t.testo);
        assert!(t.testo.ends_with("parole numero 39") && !t.testo.contains("Intro"), "{}", t.testo);
        assert_eq!(t.secondi, 156);
    }

    #[test]
    fn senza_trascrizione() {
        let capitoli = "0:00 Introduzione\n0:48 Presentazione di Jared Friedman\n1:45 Il grafico virale del codice sorgente di YC\n4:49 Come YC ha creato il suo software interno\n6:03 Dentro Bookface\n12:43 Strumenti software per fondatori\n17:28 I partner";
        for t in ["", "ciao", "Capitolo 1: solo il titolo", capitoli, &format!("{capitoli}{DOPO}"), "0:00", "99:99", "13:12\nNovità\n13:47\nx"] {
            assert!(riconosci(t).is_none(), "{t}");
        }
    }

    /// Copie vere di pagine di YouTube, se ci sono: `COPIE=cartella cargo test copie_vere -- --nocapture`.
    #[test]
    fn copie_vere() {
        let Ok(dir) = std::env::var("COPIE") else { return };
        for f in std::fs::read_dir(dir).unwrap().flatten() {
            let testo = std::fs::read_to_string(f.path()).unwrap();
            match riconosci(&testo) {
                Some(t) => println!("COPIA {:?}: {} s, {} parole, {} caratteri\n{}\n…{}", f.file_name(), t.secondi, t.parole, t.testo.len(), argomenti::primi(&t.testo, 400), t.testo.chars().rev().take(200).collect::<Vec<_>>().iter().rev().collect::<String>()),
                None => println!("COPIA {:?}: nessuna trascrizione", f.file_name()),
            }
        }
    }
}
