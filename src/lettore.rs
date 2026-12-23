//! Trasforma ciò che pubblicano le fonti (feed, pagina Anthropic, paper) in elementi dell'archivio.

use crate::archivio::{Elemento, adesso};
use crate::argomenti;
use crate::fonti::Fonte;
use regex::Regex;
use std::sync::LazyLock;

const MASSIMO_PER_FONTE: usize = 120;
const VOTI_MINIMI_PAPER: i64 = 15;

pub fn leggi(fonte: &Fonte, corpo: &[u8]) -> Result<Vec<Elemento>, String> {
    let grezzi = match fonte.tipo.as_str() {
        "anthropic" => leggi_anthropic(corpo)?,
        "paper" => leggi_paper(corpo)?,
        "feed" | "youtube" => leggi_feed(corpo)?,
        altro => return Err(format!("Tipo di fonte sconosciuto: {altro}")),
    };
    let mut elementi: Vec<Elemento> = grezzi
        .into_iter()
        .filter_map(|g| completa(fonte, g))
        .filter(|e| !fonte.filtro || argomenti::parla_di_ai(&e.titolo, &e.testo))
        .collect();
    elementi.sort_by_key(|e| std::cmp::Reverse(e.data));
    elementi.truncate(MASSIMO_PER_FONTE);
    Ok(elementi)
}

#[derive(Default)]
struct Grezzo {
    url: String,
    titolo: String,
    testo: String,
    data: Option<i64>,
    immagine: Option<String>,
}

fn completa(fonte: &Fonte, g: Grezzo) -> Option<Elemento> {
    let url = pulisci_url(&g.url)?;
    let titolo = in_testo(&g.titolo);
    if titolo.is_empty() {
        return None;
    }
    let titolo = accorcia(&titolo, 500);
    let testo = accorcia(&togli_code(&in_testo(&g.testo)), 420);
    let ora = adesso();
    let corto = fonte.e_video() && (url.contains("/shorts/") || titolo.to_lowercase().contains("#short"));
    Some(Elemento {
        argomenti: argomenti::classifica(&titolo, &testo, fonte.argomento.as_deref()),
        fonte: fonte.nome.clone(),
        video: fonte.e_video(),
        corto,
        lingua: fonte.lingua.clone(),
        // Alcuni feed annunciano date future: le riporto a oggi, altrimenti restano in cima.
        data: g.data.unwrap_or(ora).min(ora),
        immagine: g.immagine.filter(|i| immagine_ammessa(i)),
        url,
        titolo,
        testo,
    })
}

fn leggi_feed(corpo: &[u8]) -> Result<Vec<Grezzo>, String> {
    let feed = feed_rs::parser::parse(corpo).map_err(|e| format!("Il contenuto non è un feed leggibile ({e})"))?;
    Ok(feed
        .entries
        .into_iter()
        .map(|e| {
            let media = e.media.first();
            Grezzo {
                url: e
                    .links
                    .iter()
                    .find(|l| l.rel.as_deref().is_none_or(|r| r == "alternate"))
                    .or(e.links.first())
                    .map(|l| l.href.clone())
                    .unwrap_or_default(),
                titolo: e.title.map(|t| t.content).unwrap_or_default(),
                testo: e
                    .summary
                    .map(|t| t.content)
                    .or_else(|| media.and_then(|m| m.description.as_ref().map(|d| d.content.clone())))
                    .or_else(|| e.content.and_then(|c| c.body))
                    .unwrap_or_default(),
                data: e.published.or(e.updated).map(|d| d.timestamp().as_second()),
                immagine: media.and_then(|m| m.thumbnails.first()).map(|t| t.image.uri.clone()),
            }
        })
        .collect())
}

/// Nome e lingua dichiarati da un feed: servono quando l'utente aggiunge una fonte.
pub fn intestazione(corpo: &[u8]) -> Option<(String, usize)> {
    let f = feed_rs::parser::parse(corpo).ok()?;
    let autore = f.entries.first().and_then(|e| e.authors.first()).and_then(|a| a.name.clone());
    let titolo = f.title.map(|t| in_testo(&t.content)).unwrap_or_default();
    let nome = if titolo == "Videos" { autore.unwrap_or(titolo) } else { titolo };
    Some((nome, f.entries.len()))
}

/// Anthropic non pubblica un feed: leggo l'elenco dalla pagina delle news.
/// Ogni riga va letta per conto suo: le schede in evidenza, in cima, hanno la data prima del titolo.
fn leggi_anthropic(corpo: &[u8]) -> Result<Vec<Grezzo>, String> {
    static LINK: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"href="(/[^"]+|https://[^"]+)""#).unwrap());
    static TITOLO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<h[2-4][^>]*>(.*?)</h[2-4]>").unwrap());
    static TESTO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<p[^>]*>(.*?)</p>").unwrap());
    static DATA: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"<time[^>]*>([^<]+)</time>").unwrap());
    let base = url::Url::parse("https://www.anthropic.com/").expect("indirizzo valido");
    let html = String::from_utf8_lossy(corpo);
    let trovati: Vec<Grezzo> = html
        .split("data-listing-row=")
        .skip(1)
        .filter_map(|riga| {
            let primo = |r: &Regex| r.captures(riga).map(|c| c[1].to_owned());
            let data = chrono::NaiveDate::parse_from_str(primo(&DATA)?.trim(), "%b %d, %Y").ok()?;
            Some(Grezzo {
                url: base.join(&primo(&LINK)?).ok()?.into(),
                titolo: primo(&TITOLO)?,
                testo: primo(&TESTO).unwrap_or_default(),
                data: Some(data.and_hms_opt(12, 0, 0)?.and_utc().timestamp()),
                immagine: None,
            })
        })
        .collect();
    if trovati.is_empty() {
        return Err("La pagina delle news è cambiata e non riesco più a leggerla".into());
    }
    Ok(trovati)
}

/// Paper segnalati dalla comunità di Hugging Face: tengo solo quelli con un minimo di voti.
fn leggi_paper(corpo: &[u8]) -> Result<Vec<Grezzo>, String> {
    let v: serde_json::Value = serde_json::from_slice(corpo).map_err(|e| format!("Risposta non leggibile ({e})"))?;
    let elenco = v.as_array().ok_or("Risposta inattesa")?;
    Ok(elenco
        .iter()
        .filter_map(|x| {
            let p = &x["paper"];
            if p["upvotes"].as_i64().unwrap_or(0) < VOTI_MINIMI_PAPER {
                return None;
            }
            let data = p["submittedOnDailyAt"].as_str().or(p["publishedAt"].as_str())?;
            Some(Grezzo {
                url: format!("https://huggingface.co/papers/{}", p["id"].as_str()?),
                titolo: p["title"].as_str()?.to_owned(),
                testo: p["ai_summary"].as_str().or(p["summary"].as_str()).unwrap_or_default().to_owned(),
                data: chrono::DateTime::parse_from_rfc3339(data).ok().map(|d| d.timestamp()),
                immagine: None,
            })
        })
        .collect())
}

/// Accetta solo http(s) e toglie i parametri di tracciamento.
pub fn pulisci_url(grezzo: &str) -> Option<String> {
    let mut u = url::Url::parse(grezzo.trim()).ok()?;
    if !matches!(u.scheme(), "http" | "https") {
        return None;
    }
    let utili: Vec<(String, String)> = u
        .query_pairs()
        .filter(|(k, _)| !k.starts_with("utm_") && !matches!(k.as_ref(), "ref" | "fbclid" | "gclid" | "mc_cid" | "mc_eid"))
        .map(|(k, v)| (k.into_owned(), v.into_owned()))
        .collect();
    if utili.is_empty() {
        u.set_query(None);
    } else if utili.len() != u.query_pairs().count() {
        u.query_pairs_mut().clear().extend_pairs(utili);
    }
    u.set_fragment(None);
    Some(u.into())
}

/// Le immagini le chiede la finestra: solo cifrate e solo da internet.
pub fn immagine_ammessa(url: &str) -> bool {
    url.starts_with("https://") && crate::rete::sembra_pubblico(url)
}

/// Toglie commenti, script, stili e figure in una sola passata. Se una chiusura manca, manca anche per
/// i blocchi successivi: ricercarla ogni volta permetterebbe a una pagina ostile di bloccare il programma per ore.
fn senza_blocchi(s: &str) -> String {
    static APRE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<!--|<(?:script|style|figure)\b").unwrap());
    static CHIUDE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)</(?:script|style|figure)>").unwrap());
    let mut fuori = String::with_capacity(s.len());
    let (mut cerca, mut copia) = (0, 0);
    let (mut commenti, mut altri) = (true, true);
    while let Some(a) = APRE.find_at(s, cerca).filter(|_| commenti || altri) {
        let commento = a.as_str() == "<!--";
        let si_chiude = if commento { &mut commenti } else { &mut altri };
        let fine = match (*si_chiude, commento) {
            (false, _) => None,
            (true, true) => s[a.end()..].find("-->").map(|i| a.end() + i + 3),
            (true, false) => CHIUDE.find_at(s, a.end()).map(|m| m.end()),
        };
        match fine {
            Some(f) => {
                fuori.push_str(&s[copia..a.start()]);
                fuori.push(' ');
                (cerca, copia) = (f, f);
            }
            None => {
                *si_chiude = false;
                cerca = a.end();
            }
        }
    }
    fuori.push_str(&s[copia..]);
    fuori
}

pub fn in_testo(html: &str) -> String {
    static TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)</?[a-zA-Z][^>]*>").unwrap());
    // Molti feed codificano l'HTML due volte: decodifico, tolgo i tag e decodifico ancora.
    let uno = html_escape::decode_html_entities(html);
    let blocchi = senza_blocchi(&uno);
    let senza = TAG.replace_all(&blocchi, " ");
    let due = html_escape::decode_html_entities(&senza);
    due.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn togli_code(s: &str) -> String {
    static CODA: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\s*(?:The post .{0,300} appeared first on .*|L.articolo .{0,300} proviene da .*|Continua a leggere.*|Read full article.*|Leggi (?:tutto|l.articolo).*|\[(?:…|\.\.\.|&hellip;)\]|Comments)\s*$").unwrap()
    });
    CODA.replace(s, "").into_owned()
}

pub fn accorcia(s: &str, n: usize) -> String {
    let p = argomenti::primi(s, n);
    if p.len() == s.len() {
        return s.to_owned();
    }
    let taglio = p.rfind(' ').unwrap_or(p.len());
    format!("{}…", p[..taglio].trim_end_matches([',', '.', ';', ':', ' ', '-']))
}

#[cfg(test)]
mod test {
    use super::*;

    fn fonte(tipo: &str) -> Fonte {
        Fonte {
            nome: "Prova".into(), tipo: tipo.into(), indirizzo: String::new(), lingua: "it".into(),
            gruppo: String::new(), filtro: false, argomento: None, attiva: true,
        }
    }

    #[test]
    fn testo_pulito() {
        assert_eq!(in_testo("&lt;p&gt;L&#8217;AI &amp;amp; noi&lt;/p&gt;<script>x</script>"), "L’AI & noi");
        assert_eq!(in_testo("se a < b e c > d"), "se a < b e c > d");
        assert_eq!(togli_code("Ciao. The post Ciao appeared first on Sito."), "Ciao.");
    }

    #[test]
    fn url_pericolosi_e_tracciamento() {
        assert_eq!(pulisci_url("javascript:alert(1)"), None);
        assert_eq!(pulisci_url("https://a.it/x?utm_source=rss&id=3#c").unwrap(), "https://a.it/x?id=3");
        assert_eq!(pulisci_url("https://a.it/x?utm_source=rss").unwrap(), "https://a.it/x");
        assert_eq!(pulisci_url("https://www.youtube.com/watch?v=abc").unwrap(), "https://www.youtube.com/watch?v=abc");
    }

    #[test]
    fn pagina_anthropic() {
        // La scheda in evidenza ha la data prima del titolo: non deve contaminare l'elenco.
        let html = r#"<a href="/news/announcements">A</a><time>Dec 5, 2026</time><a href="/due"><h3>Secondo</h3></a>
            <li data-listing-row="1"><a href="/news/uno"><h3 class="x">Primo &amp; solo</h3></a><p>Testo uno</p>
            <a href="/news/policy">Policy</a><time>Oct 15, 2026</time></li>
            <li data-listing-row="2"><a href="/due"><h3>Secondo</h3></a><time>Oct 14, 2026</time></li>
            <li data-listing-row="3"><a href="/tre"><h3>Senza data</h3></a></li>"#;
        let g = leggi_anthropic(html.as_bytes()).unwrap();
        assert_eq!(g.len(), 2);
        assert_eq!((g[0].url.as_str(), g[1].url.as_str()), ("https://www.anthropic.com/news/uno", "https://www.anthropic.com/due"));
        assert_eq!(g[0].data.unwrap() - g[1].data.unwrap(), 86400);
        assert!(leggi_anthropic(b"<html></html>").is_err());
    }

    #[test]
    fn video_youtube_e_shorts() {
        let xml = r#"<feed xmlns:media="http://search.yahoo.com/mrss/" xmlns="http://www.w3.org/2005/Atom"><title>C</title>
          <entry><id>yt:video:a</id><title>GPT spiegato</title><link rel="alternate" href="https://www.youtube.com/watch?v=a"/>
          <published>2026-12-10T09:32:06+00:00</published><media:group><media:title>GPT spiegato</media:title>
          <media:thumbnail url="https://i4.ytimg.com/vi/a/hqdefault.jpg" width="480" height="360"/><media:description>Descrizione</media:description></media:group></entry>
          <entry><id>yt:video:b</id><title>Breve</title><link rel="alternate" href="https://www.youtube.com/shorts/b"/>
          <published>2026-12-09T09:32:06+00:00</published></entry></feed>"#;
        let e = leggi(&fonte("youtube"), xml.as_bytes()).unwrap();
        assert_eq!(e.len(), 2);
        assert!(e[0].video && !e[0].corto && e[1].corto);
        assert_eq!(e[0].testo, "Descrizione");
        assert_eq!(e[0].immagine.as_deref(), Some("https://i4.ytimg.com/vi/a/hqdefault.jpg"));
    }
}
