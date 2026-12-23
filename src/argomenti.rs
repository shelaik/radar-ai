//! Riconoscimento dei contenuti che parlano di AI e assegnazione degli argomenti.

use regex::Regex;
use std::sync::LazyLock;

pub struct Argomento {
    pub id: &'static str,
    pub nome: &'static str,
    parole: Regex,
}

fn re(s: &str) -> Regex {
    Regex::new(&format!(r"(?i)\b(?:{s})\b")).expect("espressione valida")
}

/// Le sigle vanno cercate in maiuscolo: in italiano "ai" è una preposizione.
static SIGLE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(?:AI|IA|A\.I\.|LLMs?|AGI|RAG)\b").unwrap());
static TERMINI: LazyLock<Regex> = LazyLock::new(|| {
    re(r"intelligenz[ae] artificial[ei]|artificial intelligence|machine learning|deep learning|ret[ei] neural[ei]|neural nets?|neural networks?|chatgpt|gpt-?\d[\w.]*|openai|anthropic|claude|gemini|deepmind|deepseek|mistral|copilot|midjourney|stable diffusion|hugging ?face|qwen\d*|llama|grok|perplexity|chatbots?|generativ[aei]|generative|modell[oi] linguistic[oi]|language models?|deepfakes?|transformer|agentic|superintelligen\w+|diffusion models?|reinforcement learning|nemotron|kimi")
});

static ELENCO: LazyLock<Vec<Argomento>> = LazyLock::new(|| {
    let a = |id, nome, p: &str| Argomento { id, nome, parole: re(p) };
    vec![
        a("modelli", "Modelli e LLM",
          r"llms?|language models?|modell[oi] linguistic[oi]|foundation models?|frontier models?|modell[oi] (?:ai|ia|di frontiera)|nuovo modello|new models?|ai models?|gpt-?[\w.]+|chatgpt|claude|opus|sonnet|haiku|gemini|gemma|grok|llama|muse|mistral|qwen\d*|deepseek|kimi|glm|minimax|nemotron|phi-\d|reasoning models?|context window|benchmarks?|multimodal[ei]?|tokens?|copilot"),
        a("sviluppo", "Agenti e programmazione",
          r"agents?|agentic|agenti|agente|mcp|coding|codex|claude code|cursor|developers?|sviluppator[ei]|programmazion[ei]|programming|software engineer\w*|github|sdk|apis?|vibe coding|codice|rag|retrieval|prompt(?:s|ing)?|context engineering|workflows?|automazion[ei]|evals?|harness"),
        a("locale", "Open source e AI in locale",
          r"open[- ]source|open[- ]weights?|open models?|pesi aperti|modell[oi] apert[oi]|in locale|locally|local (?:ai|llms?|models?)|on-device|ollama|llama\.cpp|lm studio|gguf|vllm|quantiz\w+|quantizzazione|hugging ?face|transformers|self-host\w*|apache 2\.0"),
        a("ricerca", "Ricerca",
          r"research(?:ers)?|ricerca(?:tor[ei])?|papers?|arxiv|stud(?:y|ies|io)|training|pre-?training|post-?training|reinforcement learning|rlhf|fine-?tuning|attention|transformer|interpretab\w+|alignment|neural networks?|ret[ei] neural[ei]|deep learning|machine learning|distillation|theorem|mathematic\w*|matematic\w*|scaling laws?|world models?|benchmark(?:ing|s)?|embeddings?|diffusion"),
        a("media", "Immagini, video e audio",
          r"image generation|text-to-(?:image|video|speech|audio)|generazione di (?:immagini|video)|video generation|ai (?:video|art|music|images?)|midjourney|stable diffusion|flux|sora|veo|lyria|nano banana|imagen|runway|elevenlabs|suno|udio|deepfakes?|voice (?:ai|cloning|models?|agents?)|speech|voce|music(?:a|ians?)?|photoshop|adobe|figma|film(?:maker)?s?|hollywood|immagin[ei]|3d"),
        a("hardware", "Chip e data center",
          r"chips?|gpus?|tpus?|cpus?|nvidia|amd|intel|tsmc|asml|cerebras|groq|trainium|semiconductors?|semiconduttor[ei]|data ?cent(?:er|re)s?|ai factor(?:y|ies)|supercomput\w+|compute|calcolo|energy|energia|electricity|elettricità|power grid|gigawatts?|megawatts?|blackwell|rubin|cuda|inference|inferenza|infrastruttur[ae]|infrastructure|hbm|memorie"),
        a("robotica", "Robotica e veicoli",
          r"robots?|robotics?|robotica|umanoid[ei]|humanoids?|physical ai|embodied|droni?|drones?|self-driving|autonomous (?:vehicles?|driving|cars?)|guida autonoma|robotaxis?|waymo|boston dynamics|figure ai|optimus|isaac"),
        a("prodotti", "App e dispositivi",
          r"apps?|smartphone|android|iphone|ios|apple watch|siri|alexa|whatsapp|chrome|browser|gmail|windows|assistent[ei]|assistants?|wearables?|pendant|ciondolo|occhiali|glasses|gadgets?|tv|dots?|traduttore|translat\w+|trascriv\w+|transcri\w+|abbonament[oi]|subscriptions?|plugins?|ai search|search|ricerca google|funzion[ei]|features?|voice mode|chatgpt (?:voice|for|wallet)|giocattol[oi]|toys?|smart home|laptops?|notebook|pc"),
        a("economia", "Aziende e mercato",
          r"funding|raises?|raised|finanziament[oi]|valuation|valutazione|ipos?|public offering|roadshow|antitrust|acqui(?:res?|red|sition|sizione)|merger|fusione|startups?|investors?|invest(?:ment|iment)[oi]?s?|investitor[ei]|revenue|ricavi|billions?|miliard[oi]|milion[ei]|shares?|stocks?|azioni|borsa|wall street|market|mercato|business|enterprises?|impres[ae]|aziend[ae]|ceo|partnership|earnings|pmi|layoffs"),
        a("regole", "Regole e sicurezza",
          r"ai act|regulat\w+|regolament\w+|legge|leggi|laws?|lawsuits?|sues?|sued|court|tribunale|giudice|sentenza|copyright|diritto d.autore|privacy|gdpr|garante|antitrust|commissione europea|european commission|eu|ue|congress|senate|white house|casa bianca|governance|compliance|normativ[ae]|policy|ai safety|safety|safeguards?|sicurezza|cyber\w*|security|jailbreak\w*|hackers?|malware|vulnerabilit\w+|cr[iy]ptogra\w+|crittografia|nsa|abuse|caus[ae] (?:contro|negli|a)|misuse|export controls?|pentagon|military|militar[ei]|difesa"),
        a("societa", "Lavoro, scuola e società",
          r"jobs?|lavoro|lavorator[ei]|workers?|workforce|workplace|occupazione|unemployment|recruiting|scuol[ae]|school|students?|student[ei]|education|teachers?|insegnant[ei]|università|universit(?:y|ies)|classroom|societ(?:y|à)|social media|elections?|elezioni|democra\w+|disinforma\w+|misinformation|ethic\w*|etica|etic[ohi]|filosofi\w+|philosoph\w+|cultur\w+|bambini|children|kids|teens?|mental health|companions?|journalis\w+|giornalis\w+|slop|pensiero critico"),
        a("scienza", "Scienza e salute",
          r"health(?:care)?|salute|sanità|medic\w+|clinic\w+|patients?|pazient[ei]|hospitals?|ospedal[ei]|drugs?|farmac\w+|biolog\w+|protein\w*|genom\w*|alphagenome|dna|disease|malatti[ae]|geospatial|alphafold|cancer|cancro|tumor[ei]|diagnos\w+|scien(?:ce|tists?|tific|za|ziat[oi])|chemistry|chimica|physics|fisica|climate|clima|weather|meteo|astronom\w+|neuroscien\w+|materials"),
    ]
});

pub fn elenco() -> &'static [Argomento] {
    &ELENCO
}

#[cfg(test)]
pub fn esiste(id: &str) -> bool {
    ELENCO.iter().any(|a| a.id == id)
}

/// Vero se il contenuto parla di AI: basta un segnale nel titolo, ne servono due nel testo.
pub fn parla_di_ai(titolo: &str, testo: &str) -> bool {
    if SIGLE.is_match(titolo) || TERMINI.is_match(titolo) {
        return true;
    }
    let inizio = primi(testo, 500);
    SIGLE.find_iter(inizio).count() + TERMINI.find_iter(inizio).count() >= 2
}

/// Al massimo due argomenti; il titolo pesa il triplo del testo.
pub fn classifica(titolo: &str, testo: &str, suggerito: Option<&str>) -> Vec<&'static str> {
    let inizio = primi(testo, 400);
    let mut punti: Vec<(usize, &'static str)> = ELENCO
        .iter()
        .map(|a| {
            let mut p = a.parole.find_iter(titolo).count() * 3 + a.parole.find_iter(inizio).count().min(4);
            if suggerito == Some(a.id) {
                p += 3;
            }
            (p, a.id)
        })
        .filter(|(p, _)| *p >= 2)
        .collect();
    punti.sort_by(|a, b| b.0.cmp(&a.0));
    let migliore = punti.first().map_or(0, |p| p.0);
    punti.into_iter().filter(|(p, _)| *p * 2 >= migliore).take(2).map(|(_, id)| id).collect()
}

pub fn primi(s: &str, n: usize) -> &str {
    match s.char_indices().nth(n) {
        Some((i, _)) => &s[..i],
        None => s,
    }
}

#[cfg(test)]
mod test {
    use super::*;

    #[test]
    fn filtro_ai() {
        assert!(parla_di_ai("La sicurezza è a rischio per colpa dell'AI?", ""));
        assert!(parla_di_ai("L'intelligenza artificiale in classe", ""));
        assert!(!parla_di_ai("Consigli ai genitori sui nuovi iPhone", "Ecco cosa dire ai ragazzi."));
        assert!(!parla_di_ai("Il volo per Ibiza e altre storie", "MIA CASA, l'aia e la IAEA"));
        assert!(parla_di_ai("Il dilemma di min-p nel sampling", "Come campionano gli LLM: ChatGPT e gli altri"));
    }

    #[test]
    fn argomenti_plausibili() {
        assert_eq!(classifica("Nvidia unveils new GPU for data centers", "", None)[0], "hardware");
        assert_eq!(classifica("AI Act, il regolamento europeo e il copyright", "", None)[0], "regole");
        assert_eq!(classifica("Un robot umanoide in fabbrica", "", None)[0], "robotica");
        assert_eq!(classifica("Introducing Claude Opus 5.6", "", None)[0], "modelli");
        assert!(classifica("Buone feste", "", None).is_empty());
        assert_eq!(classifica("Buone feste", "", Some("ricerca")), vec!["ricerca"]);
    }
}
