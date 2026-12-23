//! Testo di un articolo, ricavato da ciò che la sua pagina mostra a chiunque: serve all'archivio dei salvati.

use crate::argomenti;
use crate::lettore::in_testo;
use regex::Regex;
use std::collections::{HashMap, HashSet};
use std::sync::LazyLock;

/// Sotto questa lunghezza un riquadro è probabilmente un'anteprima, non l'articolo.
const MINIMO: usize = 600;
pub const MASSIMO: usize = 200_000;

struct Paragrafo {
    testo: String,
    /// Numero dell'<article> che lo contiene (0: nessuno).
    articolo: usize,
    principale: bool,
    titolo: bool,
}

/// Paragrafi, titoletti ed elenchi dell'articolo, senza menu, pubblicità e correlati.
pub fn articolo(html: &str) -> Option<String> {
    let tutti = paragrafi(html);
    let lungo = |v: &[&Paragrafo]| v.iter().map(|p| p.testo.len()).sum::<usize>();
    let mut per_articolo: HashMap<usize, usize> = HashMap::new();
    for p in tutti.iter().filter(|p| p.articolo > 0) {
        *per_articolo.entry(p.articolo).or_default() += p.testo.len();
    }
    let migliore = per_articolo.iter().max_by_key(|(i, n)| (**n, std::cmp::Reverse(**i))).map(|(i, _)| *i).unwrap_or(0);
    let nell_articolo: Vec<&Paragrafo> = tutti.iter().filter(|p| migliore > 0 && p.articolo == migliore).collect();
    let nel_principale = taglia(tutti.iter().filter(|p| p.principale).collect());
    let ovunque = taglia(tutti.iter().collect());
    let mut scelti = [nell_articolo, nel_principale, ovunque].into_iter().find(|v| lungo(v) >= MINIMO)?;
    // Un titoletto senza niente sotto introduce di solito i correlati.
    while scelti.last().is_some_and(|p| p.titolo) {
        scelti.pop();
    }
    let mut visti = HashSet::new();
    scelti.retain(|p| p.testo.len() < 60 || visti.insert(p.testo.as_str()));
    let testo = scelti.iter().map(|p| p.testo.as_str()).collect::<Vec<_>>().join("\n\n");
    (testo.len() >= MINIMO).then(|| argomenti::primi(&testo, MASSIMO).to_owned())
}

/// Se la pagina non dice dov'è l'articolo, tengo ciò che sta fra il primo e l'ultimo paragrafo vero:
/// prima ci sono i menu, dopo i correlati e la newsletter.
fn taglia(mut v: Vec<&Paragrafo>) -> Vec<&Paragrafo> {
    let vero = |p: &&Paragrafo| !p.titolo && p.testo.len() >= 80;
    let Some(primo) = v.iter().position(vero) else { return Vec::new() };
    v.truncate(v.iter().rposition(vero).map_or(0, |u| u + 1));
    v.drain(..primo);
    v
}

/// La descrizione completa scritta dall'autore del video (il parlato non è disponibile).
pub fn descrizione_video(html: &str) -> Option<String> {
    static DESCRIZIONE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#""shortDescription":("(?:[^"\\]|\\.)*")"#).unwrap());
    let testo: String = serde_json::from_str(&DESCRIZIONE.captures(html)?[1]).ok()?;
    let testo = testo.trim();
    (!testo.is_empty()).then(|| argomenti::primi(testo, MASSIMO).to_owned())
}

fn paragrafi(html: &str) -> Vec<Paragrafo> {
    static TAG: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r#"(?s)<!--.*?-->|<(/?)([a-zA-Z][a-zA-Z0-9]*)((?:[^>"']|"[^"]*"|'[^']*')*)>"#).unwrap());
    let mut fatti = Vec::new();
    let (mut pos, mut articolo, mut dentro_articolo, mut dentro_main) = (0, 0usize, 0usize, 0usize);
    // Zona da ignorare: nome del tag e quanti ne sono aperti, uno dentro l'altro.
    let mut salta: Option<(String, usize)> = None;
    let mut blocco: Option<String> = None;
    let (mut testo, mut nei_link, mut link) = (String::new(), 0usize, false);
    while let Some(c) = TAG.captures_at(html, pos) {
        let intero = c.get(0).expect("il gruppo 0 esiste sempre");
        if blocco.is_some() && salta.is_none() {
            let pezzo = &html[pos..intero.start()];
            testo.push_str(pezzo);
            if link {
                nei_link += pezzo.trim().len();
            }
        }
        pos = intero.end();
        let Some(nome) = c.get(2).map(|n| n.as_str().to_lowercase()) else { continue };
        let chiude = !c[1].is_empty();
        if matches!(nome.as_str(), "script" | "style" | "noscript" | "template" | "svg" | "iframe" | "textarea") {
            if !chiude && !c[3].ends_with('/') {
                pos = fine_di(html, &nome, pos);
            }
            continue;
        }
        if let Some((zona, aperti)) = &mut salta {
            if *zona == nome {
                if chiude { *aperti -= 1 } else { *aperti += 1 }
                if *aperti == 0 {
                    salta = None;
                }
            }
            continue;
        }
        let (e_blocco, e_link) = (matches!(nome.as_str(), "p" | "h2" | "h3" | "h4" | "li" | "blockquote" | "pre"), nome == "a");
        if e_blocco || matches!(nome.as_str(), "article" | "main" | "div" | "section" | "ul" | "ol" | "table") {
            chiudi(&mut fatti, blocco.take(), &mut testo, &mut nei_link, if dentro_articolo > 0 { articolo } else { 0 }, dentro_main > 0);
            link = false;
        }
        match (nome.as_str(), chiude) {
            ("nav" | "header" | "footer" | "aside" | "button" | "figure" | "select" | "dialog", false) => salta = Some((nome, 1)),
            ("article", false) => {
                if dentro_articolo == 0 {
                    articolo += 1;
                }
                dentro_articolo += 1;
            }
            ("article", true) => dentro_articolo = dentro_articolo.saturating_sub(1),
            ("main", false) => dentro_main += 1,
            ("main", true) => dentro_main = dentro_main.saturating_sub(1),
            ("br", _) => testo.push(if blocco.as_deref() == Some("pre") { '\n' } else { ' ' }),
            _ if e_link => link = !chiude,
            _ if e_blocco && !chiude => blocco = Some(nome),
            _ => {}
        }
    }
    fatti
}

fn fine_di(html: &str, nome: &str, da: usize) -> usize {
    let chiusura = format!("</{nome}");
    let (byte, cerca) = (html.as_bytes(), chiusura.as_bytes());
    (da..byte.len().saturating_sub(cerca.len()))
        .find(|i| byte[*i] == b'<' && byte[*i..*i + cerca.len()].eq_ignore_ascii_case(cerca))
        .unwrap_or(byte.len())
}

fn chiudi(fatti: &mut Vec<Paragrafo>, blocco: Option<String>, testo: &mut String, nei_link: &mut usize, articolo: usize, principale: bool) {
    let (grezzo, link) = (std::mem::take(testo), std::mem::take(nei_link));
    let Some(blocco) = blocco else { return };
    let pulito = if blocco == "pre" { html_escape::decode_html_entities(grezzo.trim_matches('\n')).trim_end().to_owned() } else { in_testo(&grezzo) };
    static CONTORNO: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)^(?:condividi|share|argomenti|categories:|tags:|©|.{0,25}riproduzione riservata.{0,25}|sign up or log in to comment|already a subscriber\?.{0,20})$").unwrap()
    });
    let titolo = blocco.starts_with('h');
    // "Condividi", "Pubblicità", elenchi di collegamenti: non sono parte dell'articolo.
    let frase = pulito.ends_with(['.', '!', '?', ':', '…', '"', '”', '»']);
    if pulito.is_empty() || (blocco == "p" && pulito.len() < 25 && !frase) || (!titolo && link * 10 > pulito.len() * 7) || CONTORNO.is_match(&pulito) {
        return;
    }
    let testo = match blocco.as_str() {
        "h2" => format!("## {pulito}"),
        "h3" | "h4" => format!("### {pulito}"),
        "li" => format!("- {pulito}"),
        "blockquote" => format!("> {pulito}"),
        "pre" => format!("```\n{pulito}\n```"),
        _ => pulito,
    };
    fatti.push(Paragrafo { testo, articolo, principale, titolo });
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn articolo_senza_contorno() {
        let frase = "Questa è una frase dell'articolo abbastanza lunga da contare davvero. ".repeat(6);
        let html = format!(
            r#"<html><script>if (a < b) document.write("<p>finto</p>")</script><nav><p>Menu del sito, da ignorare sempre.</p></nav>
            <article><p>Anteprima di un altro articolo, corta.</p></article>
            <ARTICLE class="a > b"><header><p>Data e autore dell'articolo, da ignorare.</p></header><p>{frase}<p>Con &amp; e <b>gras</b>setto. {frase}</p>
            <h2>Un titoletto</h2><ul><li>Primo punto</li><li><a href="/x">Un altro articolo collegato</a></li></ul>
            <aside><p>Iscriviti alla newsletter del sito, oggi.</p></aside><p>Condividi</p><pre>let a = 1;
if a &lt; 2 {{}}</pre><h3>Leggi anche</h3></ARTICLE><footer><p>Note legali del sito, da ignorare.</p></footer></html>"#
        );
        let t = articolo(&html).unwrap();
        assert!(t.starts_with("Questa è una frase") && t.contains("Con & e grassetto."), "{t}");
        assert!(t.contains("## Un titoletto\n\n- Primo punto\n\n```\nlet a = 1;\nif a < 2 {}\n```"), "{t}");
        for no in ["finto", "Menu", "Anteprima", "autore", "collegato", "newsletter", "Condividi", "Leggi anche", "legali"] {
            assert!(!t.contains(no), "resta \"{no}\": {t}");
        }
        assert_eq!(articolo("<article><p>Accedi per continuare a leggere.</p></article>"), None);
        assert_eq!(articolo("<p>testo <a href='"), None);
        // Senza <article> né <main>: via ciò che precede e segue i paragrafi veri.
        let t = articolo(&format!("<h2>I nostri podcast</h2><h3>Un altro titolo</h3><div><p>{frase}</p><h2>Capitolo</h2><p>{frase}Fine.</p></div><li>Condividi</li><h2>Newsletter</h2><p>Notizie ogni giorno.</p>")).unwrap();
        assert!(t.starts_with("Questa è") && t.contains("## Capitolo") && t.ends_with("Fine."), "{t}");
    }

    #[test]
    fn descrizione() {
        let d = descrizione_video(r#"x"shortDescription":"Riga \"uno\"\n\n00:00 Inizio 🚀","y":1"#);
        assert_eq!(d.as_deref(), Some("Riga \"uno\"\n\n00:00 Inizio 🚀"));
        assert_eq!(descrizione_video(r#""shortDescription":"","#), None);
    }
}
