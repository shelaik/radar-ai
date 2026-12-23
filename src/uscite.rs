//! Tabellone delle uscite LLM.
//!
//! Due origini pubbliche e senza chiave: il catalogo di OpenRouter (modelli aperti e proprietari,
//! con contesto e prezzi) e le pagine dei laboratori su Hugging Face (modelli a pesi aperti).
//! Le versioni quantizzate, le copie e i doppioni vengono fusi; il "rilievo" combina laboratorio,
//! gradimento su Hugging Face e quante fonti dell'archivio ne parlano.

use crate::archivio::{Riga, adesso};
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeSet, HashMap, HashSet};
use std::sync::LazyLock;

pub const URL_OPENROUTER: &str = "https://openrouter.ai/api/v1/models";
const GIORNI: i64 = 180;

struct Lab {
    nome: &'static str,
    livello: u8,
    /// Prefissi usati da OpenRouter e nomi delle organizzazioni su Hugging Face (minuscoli per il confronto).
    openrouter: &'static [&'static str],
    huggingface: &'static [&'static str],
}

const fn lab(nome: &'static str, livello: u8, openrouter: &'static [&'static str], huggingface: &'static [&'static str]) -> Lab {
    Lab { nome, livello, openrouter, huggingface }
}

static LABORATORI: &[Lab] = &[
    lab("OpenAI", 1, &["openai"], &["openai"]),
    lab("Anthropic", 1, &["anthropic"], &[]),
    lab("Google", 1, &["google"], &["google"]),
    lab("Meta", 1, &["meta", "meta-llama"], &["meta-models", "meta-llama"]),
    lab("xAI", 1, &["x-ai"], &["xai-org"]),
    lab("DeepSeek", 1, &["deepseek"], &["deepseek-ai"]),
    lab("Alibaba Qwen", 1, &["qwen"], &["Qwen"]),
    lab("Mistral", 1, &["mistralai"], &["mistralai"]),
    lab("Moonshot AI", 1, &["moonshotai"], &["moonshotai"]),
    lab("Z.ai", 1, &["z-ai"], &["zai-org"]),
    lab("MiniMax", 1, &["minimax"], &["MiniMaxAI"]),
    lab("NVIDIA", 2, &["nvidia"], &["nvidia"]),
    lab("Microsoft", 2, &["microsoft"], &["microsoft"]),
    lab("Amazon", 2, &["amazon"], &["amazon"]),
    lab("Cohere", 2, &["cohere"], &["CohereLabs"]),
    lab("Ai2", 2, &["allenai"], &["allenai"]),
    lab("IBM", 2, &["ibm-granite"], &["ibm-granite"]),
    lab("Tencent", 2, &["tencent"], &["tencent"]),
    lab("Baidu", 2, &["baidu"], &["baidu"]),
    lab("ByteDance", 2, &["bytedance-seed", "bytedance"], &["ByteDance-Seed"]),
    lab("StepFun", 2, &["stepfun", "stepfun-ai"], &["stepfun-ai"]),
    lab("Xiaomi", 2, &["xiaomi"], &["XiaomiMiMo"]),
    lab("Ant (inclusionAI)", 2, &["inclusionai"], &["inclusionAI"]),
    lab("Liquid AI", 2, &["liquid"], &["LiquidAI"]),
    lab("Thinking Machines", 2, &["thinkingmachines"], &["thinkingmachines"]),
    lab("Reflection AI", 2, &["reflection"], &["reflection-ai"]),
    lab("Prime Intellect", 2, &["prime-intellect"], &["PrimeIntellect"]),
    lab("Nous Research", 2, &["nousresearch"], &["NousResearch"]),
    lab("Perplexity", 2, &["perplexity"], &["perplexity-ai"]),
    lab("Sakana AI", 2, &["sakana"], &["SakanaAI"]),
    lab("Hugging Face", 2, &[], &["HuggingFaceTB"]),
    lab("Swiss AI", 2, &["swiss-ai"], &["swiss-ai"]),
    lab("Domyn (Italia)", 2, &["domyn"], &["domyn", "iGeniusAI"]),
    lab("Minerva, Sapienza (Italia)", 2, &[], &["sapienzanlp"]),
];

/// Organizzazioni da interrogare su Hugging Face.
pub fn organizzazioni() -> impl Iterator<Item = &'static str> {
    LABORATORI.iter().flat_map(|l| l.huggingface.iter().copied())
}

pub fn url_huggingface(org: &str) -> String {
    let campi = ["safetensors", "likes", "tags", "pipeline_tag", "createdAt", "gated"].map(|c| format!("&expand[]={c}")).concat();
    format!("https://huggingface.co/api/models?author={org}&sort=createdAt&direction=-1&limit=60{campi}")
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Modello {
    id: String,
    nome: String,
    data: i64,
    aperto: bool,
    #[serde(default)]
    contesto: Option<u64>,
    #[serde(default)]
    prezzo_in: Option<f64>,
    #[serde(default)]
    prezzo_out: Option<f64>,
    #[serde(default)]
    descrizione: String,
    #[serde(default)]
    hf: Option<String>,
    #[serde(default)]
    gradimento: u64,
    #[serde(default)]
    licenza: Option<String>,
    /// Che cosa accetta in ingresso: testo, immagini, audio, video.
    #[serde(default)]
    ingressi: Vec<String>,
    #[serde(default)]
    ragionamento: bool,
    /// Vero: Mixture of Experts. Falso: denso. Assente: il laboratorio non lo dice.
    #[serde(default)]
    moe: Option<bool>,
    #[serde(default)]
    misure: Misure,
    /// Byte da scaricare per i pesi originali.
    #[serde(default)]
    peso: Option<u64>,
    /// Hugging Face chiede di accettare le condizioni prima del download.
    #[serde(default)]
    con_richiesta: bool,
}

/// Numero di parametri, totali e attivi per ogni parola generata (nei modelli MoE).
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq)]
pub struct Misure {
    totali: Option<f64>,
    attivi: Option<f64>,
    /// Ricavati contando i pesi pubblicati, non dichiarati dal laboratorio.
    #[serde(default)]
    contati: bool,
}

impl Misure {
    fn oppure(self, altra: Misure) -> Misure {
        match self.totali {
            Some(_) => Misure { attivi: self.attivi.or(altra.attivi), ..self },
            None => Misure { attivi: self.attivi.or(altra.attivi), ..altra },
        }
    }

    /// "Qwen4 35B A3B" → 35 miliardi, 3 attivi.
    fn dal_nome(nome: &str) -> Misure {
        static TOTALI: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^(?:(\d+)x)?(\d+(?:\.\d+)?)([bmt])$").unwrap());
        static ATTIVI: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)^a(\d+(?:\.\d+)?)([bm])$").unwrap());
        let mut m = Misure::default();
        for t in nome.split([' ', '-', '_', '/']) {
            if let Some(c) = TOTALI.captures(t).filter(|_| m.totali.is_none()) {
                let volte = c.get(1).and_then(|v| v.as_str().parse::<f64>().ok()).unwrap_or(1.0);
                m.totali = quantita(&c[2], &c[3]).map(|q| q * volte);
            } else if let Some(c) = ATTIVI.captures(t) {
                m.attivi = quantita(&c[1], &c[2]);
            }
        }
        m
    }

    /// "12B active parameters out of 120B", "1.1T total and 55B active", "a 284B-parameter model".
    fn dal_testo(testo: &str) -> Misure {
        const N: &str = r"(\d+(?:\.\d+)?)\s?(B|T|M|billion|trillion|million)\b";
        static SU: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r"(?i)\bout of (?:about |roughly |a total of )?{N}")).unwrap());
        static TOTALE: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r"(?i)\b{N}[- ](?:parameters? )?total\b")).unwrap());
        static SEMPLICE: LazyLock<Regex> =
            LazyLock::new(|| Regex::new(&format!(r"(?i)(?:\b([a-z]+) )?\b{N}[- ](?:total )?param(?:eter)?s?\b")).unwrap());
        static ATTIVI: LazyLock<Regex> = LazyLock::new(|| Regex::new(&format!(r"(?i)\b{N}[- ](?:parameters? )?active\b")).unwrap());
        let prendi = |r: &Regex| r.captures(testo).and_then(|c| quantita(&c[1], &c[2]));
        let semplice = || {
            SEMPLICE
                .captures_iter(testo)
                // "activates 8B parameters" parla di quelli attivi, non del totale.
                .find(|c| c.get(1).is_none_or(|p| !p.as_str().to_lowercase().starts_with("activ")))
                .and_then(|c| quantita(&c[2], &c[3]))
        };
        Misure { totali: prendi(&SU).or_else(|| prendi(&TOTALE)).or_else(semplice), attivi: prendi(&ATTIVI), contati: false }
    }
}

fn quantita(numero: &str, unita: &str) -> Option<f64> {
    let scala = match unita.to_lowercase().chars().next()? {
        't' => 1e12,
        'b' => 1e9,
        _ => 1e6,
    };
    numero.parse::<f64>().ok().filter(|n| *n > 0.0).map(|n| n * scala)
}

fn architettura(nome: &str, testo: &str, misure: &Misure) -> Option<bool> {
    static MOE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)mixture[- ]of[- ]experts?|(?:\b|_)moe(?:\b|_)|active parameters").unwrap());
    static DENSO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(?:\b|_)dense(?:\b|_)").unwrap());
    if misure.attivi.is_some() || Misure::dal_nome(nome).attivi.is_some() || MOE.is_match(testo) {
        return Some(true);
    }
    DENSO.is_match(testo).then_some(false)
}

/// Pagina di un singolo modello, con la dimensione di ogni file.
pub fn url_deposito(id: &str) -> String {
    format!("https://huggingface.co/api/models/{id}?blobs=true")
}

/// Versioni compresse (GGUF) derivate da un modello, le più scaricate per prime.
pub fn url_compresse(id: &str) -> String {
    format!("https://huggingface.co/api/models?filter=base_model:quantized:{id}&filter=gguf&sort=downloads&direction=-1&limit=40")
}

/// Ciò che si scopre interrogando la pagina del modello; si conserva per non richiederlo ogni volta.
#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Dettagli {
    pub letto: i64,
    /// Falso se la pagina indicata dal catalogo non è pubblica.
    pub esiste: bool,
    pub pagina: Option<Modello>,
    pub compressa: Option<Compressa>,
}

#[derive(Serialize, Deserialize, Clone, Debug, Default)]
pub struct Compressa {
    pub id: String,
    pub formato: Option<String>,
    pub peso: Option<u64>,
    /// Vero se manca una versione a 4 bit e questa è la più leggera disponibile.
    #[serde(default)]
    pub minima: bool,
}

/// Un modello di cui verificare la pagina o cercare le versioni compresse.
pub struct DaVerificare {
    pub id: String,
    pub serve_pagina: bool,
}

pub fn leggi_deposito(corpo: &[u8]) -> Result<Modello, String> {
    let v: Value = serde_json::from_slice(corpo).map_err(|e| format!("Risposta non leggibile ({e})"))?;
    da_deposito(&v).ok_or_else(|| "Risposta inattesa".into())
}

/// Sceglie la versione GGUF del laboratorio stesso o di chi le pubblica da tempo per tutti;
/// scarta quelle modificate (es. "uncensored") e gli autori sconosciuti.
pub fn scegli_compressa(id: &str, corpo: &[u8]) -> Option<String> {
    const NOTI: &[&str] = &["ggml-org", "unsloth", "lmstudio-community", "bartowski"];
    static ALTERATA: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)uncensor|abliterat|heretic|distill|unfilter|decensor|merge|roleplay|\brp\b").unwrap());
    let v: Value = serde_json::from_slice(corpo).ok()?;
    let nomi: Vec<&str> = v.as_array()?.iter().filter_map(|m| m["id"].as_str()).filter(|n| !ALTERATA.is_match(n)).collect();
    let autore = |s: &str| s.split('/').next().unwrap_or("").to_lowercase();
    let laboratorio = autore(id);
    std::iter::once(laboratorio.as_str())
        .chain(NOTI.iter().copied())
        .find_map(|a| nomi.iter().find(|n| autore(n) == a))
        .map(|n| n.to_string())
}

/// Dimensione della versione a 4 bit, la più usata in locale; se manca, della più leggera.
/// Ogni versione può essere divisa in più file.
pub fn misura_compressa(id: String, corpo: &[u8]) -> Compressa {
    const QUATTRO_BIT: &[&str] = &["Q4_K_M", "Q4_K_XL", "Q4_K_S", "Q4_K", "Q4_0", "IQ4_NL", "IQ4_XS", "MXFP4", "NVFP4"];
    // Pezzi che accompagnano il modello (visione, acceleratori): da soli non servono.
    static AUSILIARI: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)(?:^|[-_./])(?:mmproj|mtp|dflash\d*|dspark|draft(?:er)?|eagle\d*|imatrix)(?:[-_./]|$)").unwrap());
    static CODA: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)(?:-\d{5}-of-\d{5})?\.gguf$").unwrap());
    // Solo formati che llama.cpp apre senza modifiche: PQ e PTQ, per esempio, ne vogliono una versione apposita.
    static FORMATO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)[-_.](i?q\d\w*|(?:mx|nv)fp\d)$").unwrap());
    let file = serde_json::from_slice::<Value>(corpo).ok().and_then(|v| Some(elenco_file(v["siblings"].as_array()?))).unwrap_or_default();
    let mut versioni: std::collections::BTreeMap<&str, u64> = Default::default();
    for (nome, peso) in &file {
        if let Some(coda) = CODA.find(nome).filter(|_| !AUSILIARI.is_match(nome)) {
            *versioni.entry(&nome[..coda.start()]).or_default() += peso;
        }
    }
    // Nessuna compressione riduce un modello a meno di un dodicesimo: sotto è un pezzo ausiliario.
    let soglia = versioni.values().max().copied().unwrap_or(0) / 12;
    let formati: Vec<(String, u64)> = versioni
        .into_iter()
        .filter(|(_, p)| *p > soglia)
        .filter_map(|(n, p)| Some((FORMATO.captures(n)?[1].to_uppercase(), p)))
        .collect();
    let quattro = QUATTRO_BIT.iter().find_map(|q| formati.iter().find(|(f, _)| f == q));
    let scelta = quattro.or_else(|| formati.iter().min_by_key(|(_, p)| *p));
    Compressa { id, formato: scelta.map(|s| s.0.clone()), peso: scelta.map(|s| s.1), minima: quattro.is_none() }
}

fn elenco_file(voci: &[Value]) -> Vec<(String, u64)> {
    voci.iter().filter_map(|f| Some((f["rfilename"].as_str()?.to_owned(), f["size"].as_u64()?))).collect()
}

fn da_deposito(m: &Value) -> Option<Modello> {
    let id = m["id"].as_str()?;
    let nome = id.split('/').nth(1)?.to_owned();
    let etichette: Vec<&str> = m["tags"].as_array()?.iter().filter_map(Value::as_str).collect();
    let pesi = &m["safetensors"];
    // Il totale di Hugging Face tiene già conto dei pesi compattati: sui modelli con un valore
    // dichiarato lo scarto è entro l'1%, al massimo il 7% quando include moduli accessori.
    let contati = pesi["total"].as_f64().filter(|t| *t > 0.0);
    let misure = Misure::dal_nome(&nome).oppure(Misure { totali: contati, attivi: None, contati: true });
    let peso = pesi["totalFileSize"].as_u64().or_else(|| {
        let file = elenco_file(m["siblings"].as_array()?);
        let somma = |consolidati: bool| -> u64 {
            file.iter()
                .filter(|(n, _)| n.ends_with(".safetensors") && !n.contains('/') && n.starts_with("consolidated") == consolidati)
                .map(|(_, p)| p)
                .sum()
        };
        // Alcuni depositi contengono gli stessi pesi in due confezioni: ne conto una.
        Some(somma(false)).filter(|p| *p > 0).or(Some(somma(true)))
    });
    let ingressi: &[&str] = match m["pipeline_tag"].as_str().unwrap_or("") {
        "image-text-to-text" => &["testo", "immagini"],
        "audio-text-to-text" => &["testo", "audio"],
        "video-text-to-text" => &["testo", "video"],
        "any-to-any" => &["testo", "immagini", "audio"],
        _ => &["testo"],
    };
    Some(Modello {
        moe: architettura(&nome, &etichette.join(" "), &misure),
        ragionamento: etichette.contains(&"reasoning") || nome.to_lowercase().contains("thinking"),
        id: id.to_owned(),
        nome,
        data: chrono::DateTime::parse_from_rfc3339(m["createdAt"].as_str()?).ok()?.timestamp(),
        aperto: true,
        hf: Some(id.to_owned()),
        gradimento: m["likes"].as_u64().unwrap_or(0),
        licenza: etichette.iter().find_map(|t| t.strip_prefix("license:")).filter(|l| *l != "other").map(str::to_owned),
        ingressi: ingressi.iter().map(|s| s.to_string()).collect(),
        misure,
        peso: peso.filter(|p| *p > 0),
        con_richiesta: m["gated"].as_str().is_some(),
        ..Default::default()
    })
}

impl Modello {
    /// Aggiunge al modello del catalogo ciò che si sa solo dalla sua pagina su Hugging Face.
    fn integra(&mut self, d: &Modello) {
        self.gradimento = self.gradimento.max(d.gradimento);
        self.licenza = self.licenza.take().or(d.licenza.clone());
        self.misure = self.misure.oppure(d.misure);
        self.moe = self.moe.or(d.moe);
        self.ragionamento |= d.ragionamento;
        self.peso = self.peso.or(d.peso);
        self.con_richiesta |= d.con_richiesta;
        if self.ingressi.is_empty() {
            self.ingressi = d.ingressi.clone();
        }
    }

    pub fn id(&self) -> &str {
        &self.id
    }
}

pub fn leggi_openrouter(corpo: &[u8]) -> Result<Vec<Modello>, String> {
    static DICE_APERTO: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)\bis (?:a|an|the) [^.]{0,40}\bopen[- ]weights?\b").unwrap());
    let v: Value = serde_json::from_slice(corpo).map_err(|e| format!("Risposta non leggibile ({e})"))?;
    let elenco = v["data"].as_array().ok_or("Risposta inattesa")?;
    let prezzo = |m: &Value, k: &str| {
        m["pricing"][k].as_str().and_then(|s| s.parse::<f64>().ok()).filter(|p| *p > 0.0).map(|p| p * 1e6)
    };
    Ok(elenco
        .iter()
        .filter_map(|m| {
            let id = m["id"].as_str()?;
            // "~" = alias "ultima versione"; ":" = varianti di servizio (batch, free, tee).
            if id.starts_with('~') || id.contains(':') || id.starts_with("openrouter/") {
                return None;
            }
            // Solo modelli linguistici: niente generatori di immagini, musica o video.
            let uscite = m["architecture"]["output_modalities"].as_array()?;
            if uscite.len() != 1 || uscite[0] != "text" {
                return None;
            }
            if ricatalogato(m["name"].as_str()?, m["created"].as_i64()?) {
                return None;
            }
            let hf = m["hugging_face_id"].as_str().filter(|s| !s.is_empty()).map(str::to_owned);
            let nome = m["name"].as_str()?.to_owned();
            let descrizione = crate::lettore::in_testo(m["description"].as_str().unwrap_or(""));
            let misure = Misure::dal_nome(&nome)
                .oppure(Misure::dal_nome(hf.as_deref().unwrap_or("")))
                .oppure(Misure::dal_testo(&descrizione));
            let ingressi = ["text", "image", "audio", "video"]
                .iter()
                .zip(["testo", "immagini", "audio", "video"])
                .filter(|(i, _)| m["architecture"]["input_modalities"].as_array().is_some_and(|a| a.iter().any(|x| x == *i)))
                .map(|(_, nome)| nome.to_owned())
                .collect();
            Some(Modello {
                id: id.to_owned(),
                moe: architettura(&format!("{nome} {}", hf.as_deref().unwrap_or("")), &descrizione, &misure),
                ragionamento: m["reasoning"].is_object(),
                ingressi,
                misure,
                nome,
                data: m["created"].as_i64()?,
                // A volte il catalogo lo scrive solo nella descrizione.
                aperto: hf.is_some() || m["is_open_weight"].as_bool().unwrap_or(false) || DICE_APERTO.is_match(&descrizione),
                contesto: m["context_length"].as_u64(),
                prezzo_in: prezzo(m, "prompt"),
                prezzo_out: prezzo(m, "completion"),
                descrizione,
                hf,
                ..Default::default()
            })
        })
        .collect())
}

/// "Pixtral Large 2502" (febbraio 2025) riaggiunto oggi al catalogo non è un'uscita.
fn ricatalogato(nome: &str, data: i64) -> bool {
    static MESE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(2[3-9])(0[1-9]|1[0-2])\b").unwrap());
    MESE.captures_iter(nome).any(|c| {
        let (anno, mese) = (2000 + c[1].parse::<i32>().unwrap_or(0), c[2].parse().unwrap_or(1));
        chrono::NaiveDate::from_ymd_opt(anno, mese, 1)
            .and_then(|d| d.and_hms_opt(0, 0, 0))
            .is_some_and(|d| data - d.and_utc().timestamp() > 120 * 86400)
    })
}

/// Il modello di un altro laboratorio ripubblicato con lo stesso nome (es. convertito in un altro formato).
fn copia_altrui(id: &str, etichette: &[&str]) -> bool {
    let semplice = |s: &str| s.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
    let Some((autore, nome)) = id.split_once('/') else { return false };
    etichette.iter().filter_map(|t| t.strip_prefix("base_model:")).filter(|b| !b.contains(':')).filter_map(|b| b.split_once('/')).any(
        |(altro, base)| !altro.eq_ignore_ascii_case(autore) && semplice(nome).starts_with(&semplice(base)),
    )
}

pub fn leggi_huggingface(corpo: &[u8]) -> Result<Vec<Modello>, String> {
    static DERIVATO: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)[-_.](?:gguf|awq|gptq|mlx|onnx|openvino|executorch|bnb|draft(?:er)?|assistant|eagle\d*|dflash\d*|dspine\d*|ubtree|embed\w*|rerank\w*|reward|rm|prm|guard|tokenizer|lora|\d-?bit)(?:[-_.]|$)").unwrap()
    });
    let v: Value = serde_json::from_slice(corpo).map_err(|e| format!("Risposta non leggibile ({e})"))?;
    let elenco = v.as_array().ok_or("Risposta inattesa")?;
    Ok(elenco
        .iter()
        .filter_map(|m| {
            let id = m["id"].as_str()?;
            let tipo = m["pipeline_tag"].as_str()?;
            if !["text-generation", "image-text-to-text", "any-to-any", "audio-text-to-text", "video-text-to-text"].contains(&tipo) {
                return None;
            }
            let etichette: Vec<&str> = m["tags"].as_array()?.iter().filter_map(Value::as_str).collect();
            let derivato = ["base_model:quantized:", "base_model:adapter:", "base_model:merge:", "base_model:drafter:"];
            if etichette.iter().any(|t| derivato.iter().any(|d| t.starts_with(d))) || DERIVATO.is_match(id) || copia_altrui(id, &etichette) {
                return None;
            }
            da_deposito(m)
        })
        .collect())
}

#[derive(Serialize, Clone)]
pub struct Variante {
    nome: String,
    url: String,
    parametri: Option<f64>,
    peso: Option<u64>,
}

#[derive(Serialize, Clone)]
pub struct Collegato {
    pub id: i64,
    titolo: String,
    url: String,
    fonte: String,
    lingua: String,
    video: bool,
    data: i64,
}

#[derive(Serialize, Clone)]
pub struct Uscita {
    pub id: String,
    pub nome: String,
    pub lab: String,
    pub data: i64,
    pub aperto: bool,
    licenza: Option<String>,
    contesto: Option<u64>,
    prezzo_in: Option<f64>,
    prezzo_out: Option<f64>,
    descrizione: String,
    gradimento: u64,
    ingressi: Vec<String>,
    ragionamento: bool,
    moe: Option<bool>,
    specialita: Option<&'static str>,
    misure: Misure,
    /// Estremi, quando la famiglia è uscita in più taglie.
    taglie: Option<(f64, f64)>,
    peso: Option<u64>,
    con_richiesta: bool,
    /// Il catalogo lo dà per aperto, ma la pagina con i pesi non è pubblica.
    pagina_assente: bool,
    compressa: Option<Compressa>,
    #[serde(skip)]
    da_catalogo: bool,
    #[serde(skip)]
    deposito: Option<String>,
    varianti: Vec<Variante>,
    openrouter: Option<String>,
    huggingface: Option<String>,
    annuncio: Option<String>,
    /// Quante fonti diverse ne parlano.
    pub copertura: usize,
    collegati: Vec<Collegato>,
    /// 0 minore, 1 rilevante, 2 di primo piano.
    pub rilievo: u8,
}

impl Uscita {
    /// Riassunto per --verifica.
    pub fn scheda(&self) -> String {
        let b = |n: Option<f64>| n.map_or("-".into(), |n| format!("{:.1}B", n / 1e9));
        let gb = |n: Option<u64>| n.map_or("-".into(), |n| format!("{:.1}GB", n as f64 / 1e9));
        format!(
            "{} rag={} moe={:?} spec={} | {}/{}{} | {} | hf={} assente={} | gguf={}",
            self.ingressi.join("+"), self.ragionamento, self.moe, self.specialita.unwrap_or("-"),
            b(self.misure.totali), b(self.misure.attivi), if self.misure.contati { " contati" } else { "" }, gb(self.peso),
            self.huggingface.as_deref().map_or("-", |u| u.trim_start_matches("https://huggingface.co/")), self.pagina_assente,
            self.compressa.as_ref().map_or("-".into(), |c| format!("{} {} {}", c.id, c.formato.as_deref().unwrap_or("?"), gb(c.peso)))
        )
    }
}

struct Gruppo {
    chiave: (String, String),
    lab: String,
    livello: u8,
    modelli: Vec<Modello>,
}

impl Gruppo {
    fn data(&self) -> i64 {
        // La data di OpenRouter è quella pubblica; su Hugging Face la pagina può nascere privata prima.
        let pubblica = self.modelli.iter().filter(|m| m.contesto.is_some()).map(|m| m.data).min();
        pubblica.or_else(|| self.modelli.iter().map(|m| m.data).min()).unwrap_or(0)
    }
}

pub fn componi(grezzi: &[(String, String)], righe: &[Riga], ufficiali: &HashSet<String>) -> Vec<Uscita> {
    let limite = adesso() - GIORNI * 86400;
    let decodifica = |origine: &str| -> Vec<Modello> {
        grezzi.iter().filter(|(o, _)| o == origine).filter_map(|(_, d)| serde_json::from_str(d).ok()).collect()
    };
    let catalogo = decodifica("openrouter");
    let mut depositi: HashMap<String, Modello> =
        decodifica("huggingface").into_iter().map(|m| (m.id.to_lowercase(), m)).collect();

    let dettagli: HashMap<String, Dettagli> = grezzi
        .iter()
        .filter(|(o, _)| o == "dettagli")
        .filter_map(|(_, d)| serde_json::from_str::<(String, Dettagli)>(d).ok())
        .collect();
    let mut gruppi: Vec<Gruppo> = Vec::new();
    for d in depositi.values_mut() {
        if let Some(p) = dettagli.get(&d.id.to_lowercase()).and_then(|x| x.pagina.as_ref()) {
            d.integra(p);
        }
    }
    for mut m in catalogo.into_iter() {
        if let Some(h) = m.hf.as_ref().map(|h| h.to_lowercase()) {
            if let Some(d) = depositi.remove(&h) {
                m.integra(&d);
            }
            if let Some(p) = dettagli.get(&h).and_then(|x| x.pagina.as_ref()) {
                m.integra(p);
            }
        }
        let prefisso = m.id.split('/').next().unwrap_or("").to_lowercase();
        let (nome_lab, livello) = match LABORATORI.iter().find(|l| l.openrouter.contains(&prefisso.as_str())) {
            Some(l) => (l.nome.to_owned(), l.livello),
            None => (m.nome.split_once(": ").map_or(prefisso, |(l, _)| l.to_owned()), 3),
        };
        if let Some((_, n)) = m.nome.split_once(": ") {
            m.nome = n.to_owned();
        }
        aggiungi(&mut gruppi, nome_lab, livello, m);
    }
    let mut resto: Vec<Modello> = depositi.into_values().collect();
    resto.sort_by(|a, b| b.gradimento.cmp(&a.gradimento).then(a.id.cmp(&b.id)));
    for mut m in resto {
        let org = m.id.split('/').next().unwrap_or("");
        let Some(l) = LABORATORI.iter().find(|l| l.huggingface.contains(&org)) else { continue };
        m.nome = nome_da_deposito(&m.nome, l.nome);
        aggiungi(&mut gruppi, l.nome.to_owned(), l.livello, m);
    }

    let mut testi: Vec<(&Riga, Vec<String>, Vec<String>)> = righe
        .iter()
        .map(|r| (r, pezzi(&r.titolo), pezzi(&format!("{} . {}", r.titolo, r.testo))))
        .collect();
    testi.sort_by_key(|t| t.0.data);

    let mut uscite: Vec<Uscita> =
        gruppi.into_iter().filter(|g| g.data() >= limite).map(|g| componi_una(g, &testi, ufficiali, &dettagli)).collect();
    uscite.sort_by(|a, b| {
        (b.data / 86400).cmp(&(a.data / 86400)).then(b.rilievo.cmp(&a.rilievo)).then(b.copertura.cmp(&a.copertura)).then(a.nome.cmp(&b.nome))
    });
    uscite
}

/// "INTELLECT-4" e "INTELLECT 4" sono lo stesso nome.
fn normale(nome: &str) -> String {
    nome.to_lowercase().replace(['-', '_'], " ")
}

fn aggiungi(gruppi: &mut Vec<Gruppo>, lab: String, livello: u8, m: Modello) {
    let chiave = (lab.to_lowercase(), normale(&famiglia(&m.nome)));
    // Taglie diverse della stessa famiglia uscite a pochi giorni di distanza sono una sola uscita.
    let vicino = gruppi.iter_mut().find(|g| g.chiave == chiave && (g.data() - m.data).abs() <= 21 * 86400);
    match vicino {
        Some(g) => g.modelli.push(m),
        None => gruppi.push(Gruppo { chiave, lab, livello, modelli: vec![m] }),
    }
}

fn componi_una(
    mut g: Gruppo,
    testi: &[(&Riga, Vec<String>, Vec<String>)],
    ufficiali: &HashSet<String>,
    dettagli: &HashMap<String, Dettagli>,
) -> Uscita {
    let data = g.data();
    g.modelli.sort_by(|a, b| b.contesto.is_some().cmp(&a.contesto.is_some()).then(b.gradimento.cmp(&a.gradimento)));
    let primo = g.modelli[0].clone();
    let nomi: BTreeSet<String> = g.modelli.iter().map(|m| normale(&m.nome)).collect();
    let nome = if nomi.len() == 1 { primo.nome.clone() } else { famiglia(&primo.nome) };

    let mut visti = HashSet::new();
    let (mut collegati, mut ultima) = (Vec::new(), data + 45 * 86400);
    ultima = ultima.min(adesso() + 86400);
    let cerca = Cercatore::nuovo(&nome);
    for (r, titolo, tutto) in testi {
        if r.data < data - 10 * 86400 || r.data > ultima {
            continue;
        }
        if cerca.trova(titolo, tutto) {
            visti.insert(r.fonte.as_str());
            collegati.push(Collegato {
                id: r.id, titolo: r.titolo.clone(), url: r.url.clone(), fonte: r.fonte.clone(),
                lingua: r.lingua.clone(), video: r.video, data: r.data,
            });
        }
    }
    let copertura = visti.len();
    let annuncio = collegati
        .iter()
        .find(|c| ufficiali.contains(&c.fonte) && !c.video && stesso_lab(&c.fonte, &g.lab))
        .map(|c| c.url.clone());
    // Prima gli annunci ufficiali, poi i contenuti in italiano, poi i più vicini all'uscita.
    collegati.sort_by_key(|c| (Some(&c.url) != annuncio.as_ref(), c.lingua != "it", (c.data - data).abs()));
    collegati.truncate(8);

    let gradimento = g.modelli.iter().map(|m| m.gradimento).max().unwrap_or(0);
    let rilievo = valuta(g.livello, gradimento, copertura, annuncio.is_some(), &nome);
    let assente = |h: &str| dettagli.get(&h.to_lowercase()).is_some_and(|d| !d.esiste);
    let deposito = g.modelli.iter().filter_map(|m| m.hf.clone()).find(|h| !assente(h));
    let aperto = g.modelli.iter().any(|m| m.aperto);
    let da_verificare = deposito.clone().or_else(|| g.modelli.iter().find_map(|m| m.hf.clone()));
    let totali: Vec<f64> = g.modelli.iter().filter_map(|m| m.misure.totali).collect();
    let (minimo, massimo) = (totali.iter().copied().fold(f64::MAX, f64::min), totali.iter().copied().fold(0.0, f64::max));
    let scheda = g.modelli.iter().find(|m| m.hf.is_some() && m.hf == deposito).unwrap_or(&primo);
    let misure = primo.misure.oppure(scheda.misure);
    let varianti = if nomi.len() > 1 {
        let mut v: Vec<Variante> = Vec::new();
        for m in &g.modelli {
            if !v.iter().any(|x| normale(&x.nome) == normale(&m.nome)) {
                let url = match &m.hf {
                    Some(h) if !assente(h) => format!("https://huggingface.co/{h}"),
                    _ => format!("https://openrouter.ai/{}", m.id),
                };
                v.push(Variante { nome: m.nome.clone(), url, parametri: m.misure.totali, peso: m.peso });
            }
        }
        v.truncate(12);
        v
    } else {
        vec![]
    };
    Uscita {
        id: format!("{}/{}/{}", g.chiave.0, g.chiave.1, data / 86400),
        nome,
        lab: g.lab,
        data,
        aperto,
        ingressi: primo.ingressi.clone(),
        ragionamento: g.modelli.iter().any(|m| m.ragionamento),
        moe: primo.moe.or(scheda.moe),
        specialita: specialita(&primo.nome, &primo.descrizione),
        misure,
        taglie: (minimo * 1.2 < massimo).then_some((minimo, massimo)),
        peso: primo.peso.or(scheda.peso),
        con_richiesta: scheda.con_richiesta,
        pagina_assente: aperto && deposito.is_none(),
        compressa: deposito.as_ref().and_then(|h| dettagli.get(&h.to_lowercase())).and_then(|d| d.compressa.clone()),
        da_catalogo: primo.contesto.is_some(),
        deposito: da_verificare,
        licenza: g.modelli.iter().find_map(|m| m.licenza.clone()),
        contesto: g.modelli.iter().filter_map(|m| m.contesto).max(),
        prezzo_in: primo.prezzo_in,
        prezzo_out: primo.prezzo_out,
        descrizione: primo.descrizione,
        gradimento,
        varianti,
        openrouter: primo.contesto.map(|_| format!("https://openrouter.ai/{}", primo.id)),
        huggingface: deposito.map(|h| format!("https://huggingface.co/{h}")),
        annuncio,
        copertura,
        collegati,
        rilievo,
    }
}

/// Impiego particolare, quando il nome o la descrizione lo dicono in modo esplicito.
fn specialita(nome: &str, descrizione: &str) -> Option<&'static str> {
    static CASI: LazyLock<Vec<(Regex, Regex, &'static str)>> = LazyLock::new(|| {
        [
            (r"\bmt\d*\b|translat", r"translation model", "traduzione"),
            (r"^med|sante|\bmedical|health", r"medical (?:\w+[- ]){0,2}model", "medicina"),
            (r"coder|codestral|devstral|\bcode\b", r"\b(?:coding|code) model", "programmazione"),
            (r"docling|\bocr\b", r"\bocr model|document (?:parsing|understanding) model", "lettura di documenti"),
            (r"\bcyber\b", r"cybersecurity model|security research", "sicurezza informatica"),
            (r"guard|safety", r"(?:safety|moderation) (?:classifier|model)", "controllo dei contenuti"),
            (r"\bmath|prover", r"theorem prov", "matematica"),
        ]
        .map(|(n, d, s)| (Regex::new(&format!("(?i){n}")).unwrap(), Regex::new(&format!("(?i){d}")).unwrap(), s))
        .into()
    });
    CASI.iter().find(|(n, d, _)| n.is_match(nome) || d.is_match(descrizione)).map(|c| c.2)
}

/// Modelli aperti di cui conviene leggere la pagina: quelli del catalogo (per sapere se il link esiste)
/// e quelli di rilievo (per le dimensioni e le versioni compresse).
pub fn da_verificare(uscite: &[Uscita], grezzi: &[(String, String)]) -> Vec<DaVerificare> {
    let ora = adesso();
    let elencati: HashSet<String> = grezzi
        .iter()
        .filter(|(o, _)| o == "huggingface")
        .filter_map(|(_, d)| serde_json::from_str::<Modello>(d).ok())
        .map(|m| m.id.to_lowercase())
        .collect();
    let letti: HashMap<String, Dettagli> =
        grezzi.iter().filter(|(o, _)| o == "dettagli").filter_map(|(_, d)| serde_json::from_str(d).ok()).collect();
    uscite
        .iter()
        .filter(|u| u.aperto && (u.da_catalogo || u.rilievo > 0))
        .filter_map(|u| {
            let id = u.deposito.clone()?;
            let chiave = id.to_lowercase();
            if let Some(d) = letti.get(&chiave) {
                // Le pagine mancanti e i modelli appena usciti cambiano in fretta, gli altri no.
                let ore = if !d.esiste { 3 } else if d.compressa.is_none() && ora - u.data < 14 * 86400 { 6 } else { 48 };
                if ora - d.letto < ore * 3600 {
                    return None;
                }
            }
            Some(DaVerificare { serve_pagina: u.peso.is_none() || !elencati.contains(&chiave), id })
        })
        .collect()
}

fn valuta(livello: u8, gradimento: u64, copertura: usize, annunciato: bool, nome: &str) -> u8 {
    static MINORE: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)\b(?:lite|nano|mini|tiny|small|preview|exp|experimental|healthcare|safeguard|guard|ocr|translate|\w*gemma|base|instant|fast)\b").unwrap()
    });
    let mut punti: i32 = match livello {
        1 => 3,
        2 => 1,
        _ => 0,
    };
    punti += match gradimento {
        3000.. => 3,
        1000.. => 2,
        300.. => 1,
        _ => 0,
    };
    punti += match copertura {
        6.. => 4,
        3.. => 3,
        2 => 2,
        1 => 1,
        _ => 0,
    };
    punti += annunciato as i32;
    punti -= MINORE.is_match(nome) as i32;
    match punti {
        6.. => 2,
        3.. => 1,
        _ => 0,
    }
}

fn stesso_lab(fonte: &str, lab: &str) -> bool {
    let prima = |s: &str| s.split([' ', ',', '(']).next().unwrap_or("").to_lowercase();
    prima(fonte) == prima(lab)
}

/// "NVIDIA-Nemotron-X-30B-BF16" → "Nemotron X 30B".
fn nome_da_deposito(nome: &str, lab: &str) -> String {
    static FORMATI: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(r"(?i)[-_ ](?:bf16|fp8|fp16|fp4|mxfp\d|nvfp4|int[48]|hf|instruct|it|chat|base|original|qat)(?:$|[-_ ])").unwrap()
    });
    let mut n = nome.to_owned();
    while let Some(m) = FORMATI.find(&n) {
        n.replace_range(m.range(), if m.end() == n.len() { "" } else { "-" });
    }
    let n = n.replace(['-', '_'], " ");
    let prima = lab.split(' ').next().unwrap_or("");
    let n = match n.split_once(' ') {
        Some((p, resto)) if p.eq_ignore_ascii_case(prima) && resto.len() > 3 => resto.to_owned(),
        _ => n,
    };
    if let Some(resto) = n.strip_prefix("gpt ") {
        return format!("GPT {resto}");
    }
    let mut c = n.chars();
    c.next().map_or(String::new(), |p| p.to_uppercase().chain(c).collect())
}

/// Toglie le taglie: "Qwen4 35B A3B" → "Qwen4".
fn famiglia(nome: &str) -> String {
    static TAGLIA: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"(?i)^(?:\d+(?:\.\d+)?[bmkt]|[ae]\d+(?:\.\d+)?b|\d+x\d+(?:\.\d+)?b|\d+e|instruct|it|base|chat)$").unwrap());
    let tenute: Vec<&str> = nome.split([' ', '-', '_']).filter(|t| !t.is_empty() && !TAGLIA.is_match(t)).collect();
    if tenute.is_empty() {
        return nome.to_owned();
    }
    // Se non c'è nulla da togliere conservo la grafia originale (es. "GPT-6").
    if tenute.len() == nome.split([' ', '-', '_']).count() { nome.to_owned() } else { tenute.join(" ") }
}

/// Spezza in parole e numeri: "Qwen4-35B" → qwen, 4, 35, b. I decimali restano interi ("5.6").
fn pezzi(s: &str) -> Vec<String> {
    static P: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\d+(?:\.\d+)*|\p{L}+").unwrap());
    P.find_iter(&s.to_lowercase()).map(|m| m.as_str().to_owned()).collect()
}

struct Cercatore {
    sequenze: Vec<Vec<String>>,
    insieme: Option<Vec<String>>,
}

impl Cercatore {
    fn nuovo(nome: &str) -> Self {
        let mut base = pezzi(&famiglia(nome));
        // Gli articoli non riportano la data interna della versione ("V4.1 Flash 1214").
        while base.len() > 2 && base.last().is_some_and(|u| u.len() >= 4 && u.chars().all(|c| c.is_ascii_digit())) {
            base.pop();
        }
        let ha_numero = |v: &[String]| v.iter().any(|p| p.chars().any(|c| c.is_ascii_digit()));
        let lunga = |v: &[String]| v.iter().map(String::len).sum::<usize>() >= 5;
        let mut sequenze = Vec::new();
        // Un nome di una sola parola comune darebbe falsi collegamenti.
        if base.len() >= 2 && lunga(&base) {
            sequenze.push(base.clone());
        }
        // "Opus 5.6" vale quanto "Claude Opus 5.6".
        if base.len() >= 3 && ha_numero(&base[1..]) && base[1].len() >= 4 {
            sequenze.push(base[1..].to_vec());
        }
        let insieme = (base.len() >= 3 && ha_numero(&base)).then_some(base);
        Self { sequenze, insieme }
    }

    fn trova(&self, titolo: &[String], tutto: &[String]) -> bool {
        self.sequenze.iter().any(|s| tutto.windows(s.len()).any(|w| w == s.as_slice()))
            || self.insieme.as_ref().is_some_and(|i| i.iter().all(|p| titolo.contains(p)))
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn famiglie_e_nomi() {
        assert_eq!(famiglia("Qwen4 35B A3B"), "Qwen4");
        assert_eq!(famiglia("GPT-6.3 Astra"), "GPT-6.3 Astra");
        assert_eq!(nome_da_deposito("NVIDIA-Nemotron-Labs-Dory2.0-4B-BF16", "NVIDIA"), "Nemotron Labs Dory2.0 4B");
        assert_eq!(nome_da_deposito("medgemma-2-26B-A4B-it", "Google"), "Medgemma 2 26B A4B");
        assert_eq!(nome_da_deposito("Qwen4-35B-A3B-FP8", "Alibaba Qwen"), "Qwen4 35B A3B");
    }

    #[test]
    fn parametri_dal_nome_e_dal_testo() {
        let m = |t: Option<f64>, a: Option<f64>| Misure { totali: t, attivi: a, contati: false };
        assert_eq!(Misure::dal_nome("Qwen4 35B A3B"), m(Some(35e9), Some(3e9)));
        assert_eq!(Misure::dal_nome("mistralai/Mistral-Large-4-1T-A52B"), m(Some(1e12), Some(52e9)));
        assert_eq!(Misure::dal_nome("Mixtral-8x7B"), m(Some(56e9), None));
        assert_eq!(Misure::dal_nome("GPT-6.3 Astra"), m(None, None));
        // Frasi reali del catalogo.
        assert_eq!(Misure::dal_testo("INTELLECT-4 is a 284B-parameter Mixture-of-Experts"), m(Some(284e9), None));
        assert_eq!(Misure::dal_testo("a transformer with 1.1T total and 55B active parameters"), m(Some(1.1e12), Some(55e9)));
        assert_eq!(Misure::dal_testo("model with 12B active parameters out of 120B total"), m(Some(120e9), Some(12e9)));
        assert_eq!(Misure::dal_testo("architecture with 309B total parameters and 15B active"), m(Some(309e9), Some(15e9)));
        assert_eq!(Misure::dal_testo("It has 280 billion total parameters"), m(Some(280e9), None));
        assert_eq!(Misure::dal_testo("Kimi K3 is a 2.8T parameter open-weight"), m(Some(2.8e12), None));
        assert_eq!(Misure::dal_testo("It activates 8B parameters on input and 16B on output"), m(None, None));
        assert_eq!(Misure::dal_testo("Costs less than 5B tokens"), m(None, None));
    }

    #[test]
    fn pagina_su_hugging_face() {
        let pagina = |nome: &str, pesi: &str, file: &str| {
            leggi_deposito(format!(r#"{{"id":"x/{nome}","createdAt":"2026-12-01T00:00:00Z","likes":1,"gated":false,"pipeline_tag":"image-text-to-text","tags":["x_moe"],{pesi}"siblings":[{file}]}}"#).as_bytes()).unwrap()
        };
        let m = pagina("Uno", r#""safetensors":{"parameters":{"BF16":27800000000},"total":27800000000,"totalFileSize":55600000000},"#, "");
        assert_eq!((m.misure.totali, m.misure.contati, m.peso, m.moe), (Some(27.8e9), true, Some(55_600_000_000), Some(true)));
        // Pesi compattati: Hugging Face riporta comunque il totale giusto (qui gpt-oss-20b).
        let m = pagina("Due", r#""safetensors":{"parameters":{"BF16":1804459584,"U8":19110297600},"total":20914757184,"totalFileSize":13761353259},"#, "");
        assert_eq!((m.misure.totali, m.misure.contati, m.peso), (Some(20914757184.0), true, Some(13761353259)));
        // Senza riepilogo sommo i file, contando una volta sola le confezioni doppie.
        let m = pagina("Tre-7B", "", r#"{"rfilename":"consolidated.safetensors","size":70},{"rfilename":"model-1.safetensors","size":40},{"rfilename":"model-2.safetensors","size":30},{"rfilename":"README.md","size":5}"#);
        assert_eq!((m.misure.totali, m.peso), (Some(7e9), Some(70)));
    }

    #[test]
    fn versioni_compresse() {
        let elenco = br#"[{"id":"tizio/M-Uncensored-GGUF"},{"id":"sconosciuto/M-GGUF"},{"id":"unsloth/M-GGUF"},{"id":"unsloth/M-distill-GGUF"}]"#;
        assert_eq!(scegli_compressa("lab/M", elenco).as_deref(), Some("unsloth/M-GGUF"));
        assert_eq!(scegli_compressa("lab/M", br#"[{"id":"unsloth/M-GGUF"},{"id":"Lab/M-GGUF"}]"#).as_deref(), Some("Lab/M-GGUF"));
        assert_eq!(scegli_compressa("lab/M", br#"[{"id":"sconosciuto/M-GGUF"}]"#), None);
        let c = misura_compressa("u/M".into(), br#"{"siblings":[{"rfilename":"Q4_K_M/M-Q4_K_M-00001-of-00002.gguf","size":10},{"rfilename":"Q4_K_M/M-Q4_K_M-00002-of-00002.gguf","size":5},{"rfilename":"mmproj-Q4_K_M.gguf","size":1},{"rfilename":"M-Q8_0.gguf","size":30}]}"#);
        assert_eq!((c.formato.as_deref(), c.peso), (Some("Q4_K_M"), Some(15)));
        // Nomi e pesi (in decimi di GB) presi da pagine reali.
        let misura = |file: &[(&str, u64)]| {
            let voci: Vec<String> = file.iter().map(|(n, p)| format!(r#"{{"rfilename":"{n}.gguf","size":{p}}}"#)).collect();
            let c = misura_compressa("u/M".into(), format!(r#"{{"siblings":[{}]}}"#, voci.join(",")).as_bytes());
            (c.formato.unwrap_or_default(), c.peso.unwrap_or(0), c.minima)
        };
        let qwen = [("Qwen3.8-Flash-Next-IQ4_NL-00001-of-00002", 500), ("Qwen3.8-Flash-Next-IQ4_NL-00002-of-00002", 520), ("Qwen3.8-Flash-Next-Q8_0", 1626), ("dflash-Qwen3.8-Flash-Next-Q4_0", 4), ("mtp-Qwen3.8-Flash-Next-Q4_0", 22)];
        assert_eq!(misura(&qwen), ("IQ4_NL".into(), 1020, false));
        assert_eq!(misura(&[("Muse-Glimmer-1.5-30B-INT4-Q4_K", 157), ("dflash-Muse-Glimmer-1.5-30B-INT4-Q4_K", 19)]), ("Q4_K".into(), 157, false));
        assert_eq!(misura(&[("UD-Q4_K_XL/M-UD-Q4_K_XL-00001-of-00002", 100), ("UD-Q4_K_XL/M-UD-Q4_K_XL-00002-of-00002", 97), ("UD-IQ1_M/M-UD-IQ1_M", 97)]), ("Q4_K_XL".into(), 197, false));
        assert_eq!(misura(&[("DeepSeek-V4.1-Flash-1214-Q2_K", 3348), ("DeepSeek-V4.1-Flash-1214-Q2_K_S", 2980), ("dspark-DeepSeek-V4.1-Flash-1214-MXFP4", 79)]), ("Q2_K_S".into(), 2980, true));
        assert_eq!(misura(&[("Ternary-Bonsai-2-27B-F16", 538), ("Ternary-Bonsai-2-27B-PTQ1_0", 59), ("Ternary-Bonsai-2-27B-Q2_0", 76), ("Ternary-Bonsai-2-27B-mmproj-Q8_0", 6)]), ("Q2_0".into(), 76, true));
    }

    #[test]
    fn copie_di_modelli_altrui() {
        let e = ["base_model:deepseek-ai/DeepSeek-V4.1-Flash", "base_model:finetune:deepseek-ai/DeepSeek-V4.1-Flash"];
        assert!(copia_altrui("PrimeIntellect/DeepSeek-V4.1-Flash-bf16", &e));
        assert!(!copia_altrui("deepseek-ai/DeepSeek-V4.1-Flash-1214", &e));
        assert!(!copia_altrui("allenai/Molmo3-8B", &["base_model:Qwen/Qwen3-8B"]));
        // Un modello nuovo che cita quello di partenza nel nome resta.
        assert!(!copia_altrui("NousResearch/Hermes-3-Llama-3.1-405B", &["base_model:meta-llama/Llama-3.1-405B"]));
        // I moduli acceleratori non sono modelli a sé.
        let voce = |id: &str| format!(r#"{{"id":"{id}","pipeline_tag":"text-generation","createdAt":"2026-12-01T00:00:00Z","likes":1,"tags":["x"]}}"#);
        let elenco = format!("[{},{},{}]", voce("tencent/Qwen4-35B-A3B-DSpine2-b8"), voce("LiquidAI/LFM3-1.7B-DFlash2"), voce("LiquidAI/LFM3-1.7B"));
        let nomi: Vec<String> = leggi_huggingface(elenco.as_bytes()).unwrap().into_iter().map(|m| m.id).collect();
        assert_eq!(nomi, ["LiquidAI/LFM3-1.7B"]);
    }

    #[test]
    fn pagina_inesistente_non_diventa_un_link() {
        let m = Modello { id: "z-ai/glm-9".into(), nome: "Z.ai: GLM 9".into(), data: adesso() - 86400, aperto: true, contesto: Some(1000), hf: Some("zai-org/GLM-9".into()), ..Default::default() };
        let mut grezzi = vec![("openrouter".to_string(), serde_json::to_string(&m).unwrap())];
        let u = componi(&grezzi, &[], &HashSet::new());
        assert!(u[0].huggingface.is_some());
        assert_eq!(da_verificare(&u, &grezzi).len(), 1);
        let d = Dettagli { letto: adesso(), esiste: false, ..Default::default() };
        grezzi.push(("dettagli".into(), serde_json::to_string(&("zai-org/glm-9", d)).unwrap()));
        let u = componi(&grezzi, &[], &HashSet::new());
        assert!(u[0].aperto && u[0].pagina_assente && u[0].huggingface.is_none());
        assert!(da_verificare(&u, &grezzi).is_empty());
    }

    #[test]
    fn pagina_comparsa_dopo_il_catalogo() {
        // Il catalogo non indica la pagina: se il laboratorio la pubblica, il collegamento arriva comunque.
        let m = Modello { id: "minimax/minimax-m9".into(), nome: "MiniMax: MiniMax M9".into(), data: adesso() - 86400, aperto: true, contesto: Some(1000), ..Default::default() };
        let mut grezzi = vec![("openrouter".to_string(), serde_json::to_string(&m).unwrap())];
        assert!(componi(&grezzi, &[], &HashSet::new())[0].pagina_assente);
        let h = Modello { id: "MiniMaxAI/MiniMax-M9".into(), nome: "MiniMax-M9".into(), data: adesso(), aperto: true, hf: Some("MiniMaxAI/MiniMax-M9".into()), ..Default::default() };
        grezzi.push(("huggingface".into(), serde_json::to_string(&h).unwrap()));
        let u = componi(&grezzi, &[], &HashSet::new());
        assert_eq!((u.len(), u[0].huggingface.as_deref()), (1, Some("https://huggingface.co/MiniMaxAI/MiniMax-M9")));
    }

    #[test]
    fn modelli_vecchi_ricatalogati() {
        let d = |s: &str| chrono::DateTime::parse_from_rfc3339(s).unwrap().timestamp();
        assert!(ricatalogato("Pixtral Large 2502", d("2026-11-20T00:00:00Z")));
        assert!(!ricatalogato("Mistral Large 2611", d("2026-11-20T00:00:00Z")));
        assert!(!ricatalogato("DeepSeek V4.1 Flash 1214", d("2026-12-14T00:00:00Z")));
    }

    #[test]
    fn collegamenti_con_gli_articoli() {
        let t = |nome: &str, titolo: &str| Cercatore::nuovo(nome).trova(&pezzi(titolo), &pezzi(titolo));
        assert!(t("Claude Opus 5.6", "Introducing Claude Opus 5.6 and Claude Sonnet 5.6"));
        assert!(t("Claude Opus 5.6", "Opus 5.6 alla prova"));
        assert!(t("Mistral 5 Flash", "Mistral 5 nano e flash: godo"));
        assert!(t("DeepSeek V4.1 Flash 1214", "DeepSeek V4.1 Flash è più veloce"));
        assert!(t("Qwen4 35B A3B", "Qwen 4 in locale"));
        assert!(!t("GPT-6", "GPT-6.3 Astra è uscito"));
        assert!(!t("Claude Opus 5.6", "Claude Opus 5.5 resta disponibile"));
        assert!(!t("Juice", "Orange juice"));
    }

    #[test]
    fn catalogo_senza_doppioni() {
        let j = |id: &str, nome: &str, out: &str, hf: &str| {
            format!(r#"{{"id":"{id}","name":"{nome}","created":{},"hugging_face_id":{hf},"is_open_weight":false,"context_length":1000,"description":"","architecture":{{"output_modalities":["{out}"]}},"pricing":{{"prompt":"0.000004","completion":"0"}}}}"#, adesso() - 86400)
        };
        let corpo = format!(
            r#"{{"data":[{},{},{},{}]}}"#,
            j("anthropic/claude-x-1", "Anthropic: Claude X 1", "text", "null"),
            j("anthropic/claude-x-1:batch", "Anthropic: Claude X 1 (batch)", "text", "null"),
            j("google/lyria", "Google: Lyria", "audio", "null"),
            j("qwen/qwen9-5b", "Qwen: Qwen9 5B", "text", "\"Qwen/Qwen9-5B\""),
        );
        let or = leggi_openrouter(corpo.as_bytes()).unwrap();
        assert_eq!(or.len(), 2);
        assert_eq!((or[0].prezzo_in, or[0].prezzo_out), (Some(4.0), None));
        let data = chrono::Utc::now().to_rfc3339();
        let hf = |id: &str, tag: &str| format!(r#"{{"id":"{id}","createdAt":"{data}","likes":4000,"pipeline_tag":"text-generation","tags":["license:apache-2.0"{tag}]}}"#);
        let corpo = format!("[{},{},{}]", hf("Qwen/Qwen9-5B", ""), hf("Qwen/Qwen9-70B", ""), hf("Qwen/Qwen9-5B-FP8", r#","base_model:quantized:Qwen/Qwen9-5B""#));
        let hf = leggi_huggingface(corpo.as_bytes()).unwrap();
        assert_eq!(hf.len(), 2);
        let grezzi: Vec<(String, String)> = or.iter().map(|m| ("openrouter".into(), serde_json::to_string(m).unwrap()))
            .chain(hf.iter().map(|m| ("huggingface".into(), serde_json::to_string(m).unwrap()))).collect();
        let u = componi(&grezzi, &[], &HashSet::new());
        assert_eq!(u.len(), 2, "{:?}", u.iter().map(|x| &x.nome).collect::<Vec<_>>());
        let q = u.iter().find(|x| x.nome == "Qwen9").unwrap();
        assert_eq!((q.varianti.len(), q.aperto, q.rilievo), (2, true, 2));
        assert_eq!(q.licenza.as_deref(), Some("apache-2.0"));
    }
}
