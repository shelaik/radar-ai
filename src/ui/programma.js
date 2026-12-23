"use strict";

const $ = (id) => document.getElementById(id);
const VISTE = [["notizie", "Notizie"], ["uscite", "Uscite LLM"], ["video", "Video"], ["salvati", "Salvati"], ["fonti", "Fonti"]];
const GRUPPI = [
  ["laboratori", "Laboratori, annunci ufficiali"], ["ricerca", "Ricerca"], ["testate", "Testate internazionali"],
  ["analisi", "Analisi e newsletter"], ["italia", "Italia"], ["video-it", "YouTube, canali italiani"],
  ["video-en", "YouTube, canali internazionali"], ["modelli", "Uscite LLM"],
];

const predefinite = {
  vista: "notizie", argomento: "", lingua: "", tipo: "", giorni: 7, giorniVideo: 30, linguaVideo: "",
  pesi: "", minori: false, lab: "", tema: "auto", testi: true, rimandata: "", usata: "",
};
let scelte = { ...predefinite };
try { scelte = { ...predefinite, ...JSON.parse(localStorage.getItem("scelte") || "{}") }; } catch { /* scelte illeggibili: uso le predefinite */ }
let cerca = "";
let dati = { elementi: [], doppioni: {} };
let uscite = [];
let fonti = [];
let argomenti = [];
let ultimo = null;
let caricato = false;

const ricorda = () => localStorage.setItem("scelte", JSON.stringify(scelte));

/* ---------- strumenti ---------- */

// Costruisce elementi usando solo testo: nulla di ciò che arriva dalle fonti viene interpretato come HTML.
function h(tag, attributi, ...figli) {
  const e = document.createElement(tag);
  for (const [k, v] of Object.entries(attributi || {})) {
    if (v === false || v == null) continue;
    if (k.startsWith("on")) e.addEventListener(k.slice(2), v);
    else if (k === "class") e.className = v;
    else e.setAttribute(k, v === true ? "" : v);
  }
  e.append(...figli.flat().filter((f) => f != null && f !== false));
  return e;
}

async function api(percorso, corpo) {
  const r = await fetch(percorso, corpo === undefined ? {} : {
    method: "POST", headers: { "X-Radar": "1", "Content-Type": "application/json" }, body: typeof corpo === "string" ? corpo : JSON.stringify(corpo),
  });
  const v = await r.json();
  if (!r.ok) throw new Error(v.errore || "Operazione non riuscita");
  return v;
}

let avvisoTimer;
function avvisa(testo, riuscito = false) {
  const a = $("avviso");
  a.textContent = testo;
  a.classList.toggle("riuscito", riuscito);
  a.hidden = false;
  clearTimeout(avvisoTimer);
  avvisoTimer = setTimeout(() => { a.hidden = true; }, riuscito ? 12000 : 6000);
}
const prova = (f) => async (...x) => { try { return await f(...x); } catch (e) { avvisa(e.message); } };

const fmt = (o) => new Intl.DateTimeFormat("it-IT", o);
const fOra = fmt({ hour: "2-digit", minute: "2-digit" });
const fGiorno = fmt({ weekday: "long", day: "numeric", month: "long" });
const fBreve = fmt({ day: "numeric", month: "short" });
const fMese = fmt({ month: "long", year: "numeric" });
const data = (s) => new Date(s * 1000);
const maiuscola = (s) => s.charAt(0).toUpperCase() + s.slice(1);
const chiaveGiorno = (d) => d.toDateString();

function nomeGiorno(d) {
  const ieri = new Date();
  ieri.setDate(ieri.getDate() - 1);
  if (chiaveGiorno(d) === chiaveGiorno(new Date())) return "Oggi";
  if (chiaveGiorno(d) === chiaveGiorno(ieri)) return "Ieri";
  const anno = d.getFullYear() === new Date().getFullYear() ? "" : ` ${d.getFullYear()}`;
  return maiuscola(fGiorno.format(d)) + anno;
}
function quando(s) {
  const m = Math.max(0, Math.round((Date.now() / 1000 - s) / 60));
  if (m < 60) return m <= 1 ? "adesso" : `${m} minuti fa`;
  if (m < 60 * 24) { const o = Math.round(m / 60); return o === 1 ? "un'ora fa" : `${o} ore fa`; }
  const g = Math.round(m / 1440);
  return g === 1 ? "ieri" : g < 14 ? `${g} giorni fa` : fBreve.format(data(s));
}
const migliaia = (n) => n >= 1e6 ? `${(n / 1e6).toLocaleString("it-IT", { maximumFractionDigits: 1 })}M` : `${Math.round(n / 1000)}k`;
const dollari = (n) => n.toLocaleString("it-IT", { maximumFractionDigits: n < 1 ? 3 : 2 });
const semplice = (s) => s.toLowerCase().normalize("NFD").replace(/\p{M}/gu, "");

function scelta(etichetta, voci, valore, cambia) {
  const d = h("div", { class: "scelta", role: "group", "aria-label": etichetta });
  for (const [v, nome] of voci) {
    d.append(h("button", {
      type: "button", "aria-pressed": String(v === valore),
      onclick: (e) => {
        for (const b of d.children) b.setAttribute("aria-pressed", String(b === e.currentTarget));
        cambia(v);
      },
    }, nome));
  }
  return d;
}
function tendina(etichetta, voci, valore, cambia) {
  const s = h("select", { "aria-label": etichetta, onchange: (e) => cambia(e.target.value) });
  for (const [v, nome] of voci) s.append(h("option", { value: v, selected: String(v) === String(valore) }, nome));
  return s;
}
function spunta(nome, valore, cambia) {
  return h("label", { class: "spunta" }, h("input", { type: "checkbox", checked: valore, onchange: (e) => cambia(e.target.checked) }), nome);
}
function campoCerca(suggerimento) {
  return h("input", {
    type: "search", id: "cerca", placeholder: suggerimento, "aria-label": suggerimento, value: cerca,
    oninput: (e) => { cerca = e.target.value; elenco(); },
  });
}

/* ---------- barra laterale ---------- */

function disegnaBarra() {
  $("viste").replaceChildren(...VISTE.map(([id, nome]) => h("button", {
    type: "button", "aria-current": String(scelte.vista === id), onclick: () => vai(id),
  }, nome)));
  const mostra = scelte.vista === "notizie" || scelte.vista === "video";
  $("argomenti").hidden = !mostra;
  if (!mostra) { $("argomenti").replaceChildren(); return; }
  const base = visibili(true);
  const conta = (id) => base.filter((e) => !e.letto && (!id || e.argomenti.includes(id))).length;
  $("argomenti").replaceChildren(...[["", "Tutti gli argomenti"], ...argomenti.map((a) => [a.id, a.nome])].map(([id, nome]) => {
    const n = conta(id);
    return h("button", {
      type: "button", "aria-current": String(scelte.argomento === id),
      onclick: () => { scelte.argomento = id; ricorda(); disegna(); $("vista").scrollTop = 0; },
    }, nome, h("span", { class: "conto", title: `${n} da leggere` }, n || ""));
  }));
}

const vai = prova(async (vista) => {
  const ricarica = (scelte.vista === "salvati") !== (vista === "salvati") || vista === "video" || vista === "notizie";
  scelte.vista = vista;
  cerca = "";
  ricorda();
  if (ricarica) await caricaElementi();
  if (vista === "fonti") fonti = await api("/api/fonti");
  disegna();
  $("vista").scrollTop = 0;
  $("vista").focus({ preventScroll: true });
});

/* ---------- dati ---------- */

async function caricaElementi() {
  const giorni = scelte.vista === "video" ? scelte.giorniVideo : scelte.giorni;
  dati = await api(scelte.vista === "salvati" ? "/api/elementi?salvati=1" : `/api/elementi?giorni=${giorni}`);
}
async function caricaTutto() {
  [uscite, fonti] = await Promise.all([api("/api/uscite"), api("/api/fonti"), caricaElementi()]);
  caricato = true;
}

function visibili(senzaArgomento) {
  const video = scelte.vista === "video";
  const lingua = video ? scelte.linguaVideo : scelte.vista === "notizie" ? scelte.lingua : "";
  const parole = semplice(cerca).split(/\s+/).filter(Boolean);
  return dati.elementi.filter((e) => {
    if (e.corto || (video && !e.video)) return false;
    if (scelte.vista === "notizie" && ((scelte.tipo === "video" && !e.video) || (scelte.tipo === "articoli" && e.video))) return false;
    if (lingua && e.lingua !== lingua) return false;
    if (!senzaArgomento && scelte.vista !== "salvati" && scelte.argomento && !e.argomenti.includes(scelte.argomento)) return false;
    if (!senzaArgomento && parole.length) {
      e.indice ??= semplice(`${e.titolo} ${e.testo} ${e.fonte}`);
      if (!parole.every((p) => e.indice.includes(p))) return false;
    }
    return true;
  });
}

const segnaLetti = prova(async (elementi, letto = true) => {
  const daCambiare = elementi.filter((e) => e.letto !== letto);
  if (!daCambiare.length) return;
  await api("/api/letti", { id: daCambiare.map((e) => e.id), letto });
  for (const e of daCambiare) e.letto = letto;
  disegnaBarra();
});

/* ---------- viste ---------- */

function disegna() {
  disegnaBarra();
  const v = $("vista");
  v.replaceChildren(...({ notizie: vistaNotizie, video: vistaVideo, uscite: vistaUscite, salvati: vistaSalvati, fonti: vistaFonti })[scelte.vista]());
  if (scelte.vista !== "fonti") elenco();
}

const nomeArgomento = () => argomenti.find((a) => a.id === scelte.argomento)?.nome;
const PERIODI = [[1, "Ultime 24 ore"], [7, "Ultimi 7 giorni"], [30, "Ultimi 30 giorni"], [90, "Ultimi 3 mesi"]];
const LINGUE = [["", "Tutte"], ["it", "Italiano"], ["en", "Inglese"]];

function vistaNotizie() {
  const recenti = uscite.filter((u) => u.rilievo === 2).slice(0, 5);
  return [
    h("h1", {}, nomeArgomento() || "Notizie"),
    !scelte.argomento && recenti.length ? h("section", { class: "tabellone", "aria-labelledby": "tab-t" },
      h("header", {}, h("h2", { id: "tab-t" }, "Ultime uscite LLM"), h("button", { type: "button", onclick: () => vai("uscite") }, "Tutto il tabellone")),
      recenti.map((u) => h("button", { type: "button", class: "arrivo", onclick: () => apriUscita(u.id) },
        h("span", {}, fBreve.format(data(u.data))), h("b", {}, u.nome), h("span", {}, u.lab), h("span", {}, u.aperto ? ["Pesi aperti", dimensioni(u)].filter(Boolean).join(", ") : "Proprietario")))) : "",
    h("div", { class: "filtri" },
      scelta("Tipo", [["", "Tutto"], ["articoli", "Articoli"], ["video", "Video"]], scelte.tipo, (v) => { scelte.tipo = v; ricorda(); elenco(); disegnaBarra(); }),
      scelta("Lingua delle fonti", LINGUE, scelte.lingua, (v) => { scelte.lingua = v; ricorda(); elenco(); disegnaBarra(); }),
      tendina("Periodo", PERIODI, scelte.giorni, prova(async (v) => { scelte.giorni = Number(v); ricorda(); await caricaElementi(); elenco(); disegnaBarra(); })),
      campoCerca("Cerca nelle notizie"),
      h("button", { type: "button", class: "semplice", onclick: async () => { await segnaLetti(visibili()); elenco(); } }, "Segna come letti")),
    h("div", { id: "elenco" }),
  ];
}

function vistaVideo() {
  return [
    h("h1", {}, nomeArgomento() ? `Video: ${nomeArgomento()}` : "Video"),
    h("div", { class: "filtri" },
      scelta("Canali", [["", "Tutti"], ["it", "Canali italiani"], ["en", "Canali internazionali"]], scelte.linguaVideo, (v) => { scelte.linguaVideo = v; ricorda(); elenco(); disegnaBarra(); }),
      tendina("Periodo", PERIODI, scelte.giorniVideo, prova(async (v) => { scelte.giorniVideo = Number(v); ricorda(); await caricaElementi(); elenco(); disegnaBarra(); })),
      campoCerca("Cerca nei video")),
    h("div", { id: "elenco" }),
  ];
}

function vistaSalvati() {
  const esporta = (nome, formato) => h("button", { type: "button", class: "semplice esporta", onclick: prova((ev) => esportaSalvati(ev.currentTarget, formato)) }, nome);
  const file = h("input", { type: "file", id: "file-salvati", accept: ".json,application/json", hidden: true, onchange: prova(() => importaSalvati(file)) });
  return [
    h("h1", {}, "Salvati"),
    h("p", { class: "spiega" }, "Il file per Radar AI si importa in un'altra copia del programma. Quello per un LLM si allega alla chat, per farsi riassumere o confrontare i contenuti. Sotto ogni video puoi aggiungere la trascrizione, così finisce anche nei file."),
    h("div", { class: "filtri" },
      campoCerca("Cerca nei salvati"),
      esporta("Esporta per Radar AI", "radar"), esporta("Esporta per un LLM", "llm"),
      h("button", { type: "button", class: "semplice", onclick: () => file.click() }, "Importa"), file,
      spunta("Con i testi", scelte.testi, (v) => { scelte.testi = v; ricorda(); })),
    h("p", { class: "spiega", id: "quali-salvati", role: "status" }),
    h("div", { id: "elenco" }),
  ];
}

const conta = (n, uno, tanti) => `${n.toLocaleString("it-IT")} ${n === 1 ? uno : tanti}`;

// Si esporta quello che si vede: tutti i salvati, o solo quelli trovati dalla ricerca.
async function esportaSalvati(bottone, formato) {
  const id = cerca.trim() ? visibili().map((e) => e.id) : null;
  const nome = bottone.textContent;
  bottone.disabled = true;
  bottone.textContent = "Preparo il file…";
  try {
    const r = await api("/api/salvati/prepara", { id, testi: scelte.testi });
    if (!r.quanti) throw new Error("Non c'è nulla da esportare");
    const q = new URLSearchParams({ formato, testi: scelte.testi ? "1" : "0" });
    if (id) q.set("id", id.join(","));
    const a = h("a", { href: `/api/salvati/esporta?${q}`, download: "" });
    document.body.append(a);
    a.click();
    a.remove();
    const parti = [
      r.articoli_con_testo && conta(r.articoli_con_testo, "articolo con il testo", "articoli con il testo"),
      r.articoli_solo_riassunto && conta(r.articoli_solo_riassunto, "articolo con il solo riassunto", "articoli con il solo riassunto"),
      r.video_con_trascrizione && conta(r.video_con_trascrizione, "video con la trascrizione", "video con la trascrizione"),
      r.video_solo_descrizione && conta(r.video_solo_descrizione, "video con la sola descrizione", "video con la sola descrizione"),
    ].filter(Boolean);
    avvisa(`Il file è fra i tuoi download: ${elencato(parti)}.${formato === "llm" ? ` Circa ${conta(arrotonda(r.token), "token", "token")}${r.token > 150000 ? ", troppi per alcuni modelli: puoi esportare solo una ricerca o togliere i testi" : ""}.` : ""}`, true);
  } finally {
    bottone.disabled = false;
    bottone.textContent = nome;
  }
}
const arrotonda = (n) => n < 1000 ? Math.ceil(n / 100) * 100 : Math.round(n / 1000) * 1000;

async function importaSalvati(campo) {
  const f = campo.files[0];
  if (!f) return;
  const testo = await f.text();
  campo.value = "";
  const r = await api("/api/salvati/importa", testo || " ");
  await caricaElementi();
  disegna();
  avvisa([
    r.aggiunti ? `${r.aggiunti === 1 ? "Aggiunto" : "Aggiunti"} ${conta(r.aggiunti, "contenuto", "contenuti")} ai salvati.` : "Nessun contenuto nuovo.",
    r.gia_presenti ? `${conta(r.gia_presenti, "era", "erano")} già fra i salvati.` : "",
    r.trascrizioni ? `${r.trascrizioni === 1 ? "Aggiunta" : "Aggiunte"} ${conta(r.trascrizioni, "trascrizione", "trascrizioni")} ai video che avevi già.` : "",
    r.scartati ? `${conta(r.scartati, "scartato perché non valido", "scartati perché non validi")}.` : "",
  ].filter(Boolean).join(" "), true);
}

function vistaUscite() {
  const lab = [...new Set(uscite.map((u) => u.lab))].sort((a, b) => a.localeCompare(b, "it"));
  return [
    h("h1", {}, "Uscite LLM"),
    h("p", { class: "spiega" }, "I modelli usciti negli ultimi sei mesi. In grande quelli di primo piano, scelti in base al laboratorio, al gradimento su Hugging Face e a quante delle tue fonti ne parlano. Premi una riga per sapere che cosa legge, quanto è grande e dove scaricarlo."),
    h("div", { class: "filtri" },
      scelta("Pesi", [["", "Tutti"], ["aperti", "Pesi aperti"], ["chiusi", "Proprietari"]], scelte.pesi, (v) => { scelte.pesi = v; ricorda(); elenco(); }),
      tendina("Laboratorio", [["", "Tutti i laboratori"], ...lab.map((l) => [l, l])], scelte.lab, (v) => { scelte.lab = v; ricorda(); elenco(); }),
      spunta("Mostra anche le uscite minori", scelte.minori, (v) => { scelte.minori = v; ricorda(); elenco(); }),
      campoCerca("Cerca un modello")),
    h("div", { id: "elenco" }),
  ];
}

/* ---------- elenchi ---------- */

let osservatore;
function elenco() {
  const c = $("elenco");
  if (!c) return;
  osservatore?.disconnect();
  if (scelte.vista === "uscite") return elencoUscite(c);
  let voci = visibili();
  if (scelte.vista === "salvati") {
    $("quali-salvati").textContent = cerca.trim() && voci.length ? voci.length === 1 ? "Esporti solo il contenuto trovato dalla ricerca." : `Esporti solo i ${voci.length} contenuti trovati dalla ricerca.` : "";
    for (const b of document.querySelectorAll(".esporta")) b.disabled = !voci.length;
  }
  if (!voci.length) return c.replaceChildren(vuoto());
  const presenti = new Set(voci.map((e) => e.id));
  const uniti = new Map();
  if (scelte.vista === "notizie") {
    voci = voci.filter((e) => {
      const capo = dati.doppioni[e.id];
      if (!capo || !presenti.has(capo)) return true;
      uniti.set(capo, [...(uniti.get(capo) || []), e]);
      return false;
    });
  }
  c.replaceChildren();
  let messi = 0, giorno = null, lista = null;
  const griglia = scelte.vista === "video";
  if (griglia) c.append(lista = h("ul", { class: "griglia" }));
  const altre = h("button", { type: "button", class: "semplice altre", onclick: () => aggiungi() });
  const aggiungi = () => {
    for (const e of voci.slice(messi, messi + 60)) {
      const d = data(e.data);
      if (!griglia && chiaveGiorno(d) !== giorno) {
        giorno = chiaveGiorno(d);
        altre.before(h("h2", { class: "giorno" }, nomeGiorno(d)), lista = h("ul", { class: "elenco" }));
      }
      lista.append(griglia ? cartaVideo(e) : notizia(e, uniti.get(e.id)));
    }
    messi += 60;
    altre.textContent = `Mostra altre ${Math.max(0, voci.length - messi)}`;
    if (messi >= voci.length) { altre.remove(); osservatore?.disconnect(); }
  };
  c.append(altre);
  aggiungi();
  if (altre.isConnected) {
    osservatore = new IntersectionObserver((x) => { if (x[0].isIntersecting) aggiungi(); }, { rootMargin: "600px" });
    osservatore.observe(altre);
  }
}

function vuoto() {
  let testo = "Nessun risultato con questi filtri. Prova ad allungare il periodo o a togliere un filtro.";
  if (!caricato || !ultimo) testo = "Sto raccogliendo le prime notizie dalle fonti: bastano pochi secondi.";
  else if (scelte.vista === "salvati" && cerca) testo = "Nessun salvato corrisponde alla ricerca.";
  else if (scelte.vista === "salvati") testo = "Qui trovi gli articoli e i video che salvi con il segnalibro, o che importi da un altro Radar AI.";
  return h("p", { class: "vuoto" }, testo);
}

function bottoneSalva(e) {
  const NS = "http://www.w3.org/2000/svg";
  const svg = document.createElementNS(NS, "svg");
  svg.setAttribute("viewBox", "0 0 20 20");
  svg.setAttribute("aria-hidden", "true");
  const p = document.createElementNS(NS, "path");
  p.setAttribute("d", "M5 2.5h10v15l-5-4-5 4z");
  svg.append(p);
  const nome = () => e.salvato ? "Togli dai salvati" : "Salva";
  const b = h("button", {
    type: "button", class: "salva", "aria-pressed": String(e.salvato), title: nome(), "aria-label": nome(),
    onclick: prova(async () => {
      await api("/api/salva", { id: e.id, salvato: !e.salvato });
      e.salvato = !e.salvato;
      b.setAttribute("aria-pressed", String(e.salvato));
      b.title = nome();
      b.setAttribute("aria-label", nome());
    }),
  }, svg);
  return b;
}

const gruppoDi = (nome) => fonti.find((f) => f.nome === nome)?.gruppo;

function notizia(e, uniti) {
  const li = h("li", { class: `notizia${e.letto ? " letta" : ""}` });
  const letta = () => { li.classList.add("letta"); segnaLetti([e]); };
  const apri = (ev) => { letta(); if (e.video) { ev.preventDefault(); guarda(e); } };
  li.append(
    h("time", { class: "ora", datetime: data(e.data).toISOString() }, scelte.vista === "salvati" ? fBreve.format(data(e.data)) : fOra.format(data(e.data))),
    h("div", {},
      h("h3", {}, h("a", { href: e.url, target: "_blank", rel: "noopener", onclick: apri, onauxclick: (ev) => { if (ev.button === 1) letta(); } }, e.titolo)),
      e.testo ? h("p", { class: "riassunto" }, e.testo) : "",
      h("div", { class: "origine" },
        h("strong", {}, e.fonte),
        gruppoDi(e.fonte) === "laboratori" ? h("span", { class: "ufficiale" }, "annuncio ufficiale") : "",
        e.argomenti.map((a) => h("button", { type: "button", onclick: () => { scelte.argomento = a; if (scelte.vista === "salvati") return vai("notizie"); ricorda(); disegna(); $("vista").scrollTop = 0; } }, argomenti.find((x) => x.id === a)?.nome || a)),
        scelte.vista === "salvati" && diYouTube(e) ? bottoneTrascrizione(e) : "",
        uniti ? h("span", {}, "Anche su ", uniti.flatMap((u, i) => [i ? ", " : "", h("a", { href: u.url, target: "_blank", rel: "noopener", title: u.titolo, onclick: () => segnaLetti([u]) }, u.fonte)])) : "")),
    e.video && e.immagine ? miniatura(e, () => { letta(); guarda(e); }) : h("span"),
    bottoneSalva(e));
  return li;
}

function miniatura(e, premi) {
  return h("button", { type: "button", class: "miniatura", "aria-label": `Guarda ${e.titolo}`, onclick: premi },
    h("img", { src: e.immagine, alt: "", loading: "lazy", referrerpolicy: "no-referrer" }));
}

function cartaVideo(e) {
  const apri = () => { segnaLetti([e]); guarda(e); };
  return h("li", { class: "carta-video" }, e.immagine ? miniatura(e, apri) : "",
    h("h3", {}, h("button", { type: "button", onclick: apri }, e.titolo)),
    h("div", { class: "sotto" }, h("span", {}, h("strong", {}, e.fonte), ` ${quando(e.data)}`), bottoneSalva(e)));
}

/* ---------- lettore video ---------- */

function guarda(e) {
  const id = new URL(e.url).searchParams.get("v");
  if (!id) return window.open(e.url, "_blank", "noopener");
  $("lettore-titolo").textContent = e.titolo;
  $("lettore-canale").textContent = `${e.fonte}, ${fBreve.format(data(e.data))}`;
  $("lettore-link").href = e.url;
  $("lettore-schermo").replaceChildren(h("iframe", {
    src: `https://www.youtube-nocookie.com/embed/${encodeURIComponent(id)}?autoplay=1&hl=it`, title: e.titolo,
    allow: "autoplay; encrypted-media; fullscreen; picture-in-picture", allowfullscreen: true, referrerpolicy: "strict-origin-when-cross-origin",
  }));
  $("lettore").showModal();
}
$("lettore").addEventListener("close", () => $("lettore-schermo").replaceChildren());
$("lettore").addEventListener("click", (e) => { if (e.target === $("lettore")) $("lettore").close(); });
$("lettore-chiudi").addEventListener("click", () => $("lettore").close());
$("lettore-link").addEventListener("click", () => $("lettore").close());

/* ---------- trascrizione di un video salvato ---------- */

// YouTube dà i sottotitoli solo al proprio lettore: la pagina la copia chi usa il programma.
const diYouTube = (e) => e.video && e.url.startsWith("https://www.youtube.com/");
let daTrascrivere;

function bottoneTrascrizione(e) {
  const b = h("button", { type: "button", onclick: () => {
    daTrascrivere = { e, b };
    $("tr-titolo").textContent = `Trascrizione di "${e.titolo}"`;
    $("tr-link").href = e.url;
    $("tr-testo").value = $("tr-esito").textContent = "";
    $("tr-togli").hidden = !e.trascrizione;
    $("trascrizione").showModal();
    $("tr-testo").focus();
  } }, nomeTrascrizione(e));
  return b;
}
const nomeTrascrizione = (e) => e.trascrizione ? "Trascrizione aggiunta" : "Aggiungi trascrizione";

async function scriviTrascrizione(testo) {
  const { e, b } = daTrascrivere;
  $("tr-esito").textContent = "";
  try {
    const r = await api("/api/salvati/trascrizione", { id: e.id, testo });
    e.trascrizione = testo !== null;
    b.textContent = nomeTrascrizione(e);
    $("trascrizione").close();
    avvisa(testo === null ? "Trascrizione tolta." : `Trascrizione aggiunta: ${conta(r.minuti, "minuto", "minuti")}, ${conta(r.parole, "parola", "parole")}.`, true);
  } catch (x) {
    // L'avviso normale resterebbe dietro la finestra.
    $("tr-esito").textContent = x.message;
  }
}
document.addEventListener("paste", (ev) => {
  if (!$("trascrizione").open) return;
  ev.preventDefault();
  scriviTrascrizione(ev.clipboardData.getData("text/plain"));
});
$("tr-togli").addEventListener("click", () => scriviTrascrizione(null));
$("tr-chiudi").addEventListener("click", () => $("trascrizione").close());

/* ---------- tabellone delle uscite ---------- */

function elencoUscite(c) {
  const parole = semplice(cerca).split(/\s+/).filter(Boolean);
  const voci = uscite.filter((u) => (scelte.minori || u.rilievo > 0 || (parole.length > 0))
    && (!scelte.pesi || u.aperto === (scelte.pesi === "aperti"))
    && (!scelte.lab || u.lab === scelte.lab)
    && parole.every((p) => semplice(`${u.nome} ${u.lab} ${u.varianti.map((v) => v.nome).join(" ")}`).includes(p)));
  if (!voci.length) return c.replaceChildren(vuoto());
  const t = h("div", { class: "orario" }, h("div", { class: "colonne", "aria-hidden": "true" },
    ["Data", "Modello", "Tipo", "Dimensioni", "Scarica", "Contesto", "Prezzo $"].map((x) => h("span", {}, x))));
  let mese = null;
  for (const u of voci) {
    const m = fMese.format(data(u.data));
    if (m !== mese) t.append(h("h2", { class: "mese" }, maiuscola(mese = m)));
    t.append(uscita(u));
  }
  c.replaceChildren(t);
}

const numero = (n, cifre) => n.toLocaleString("it-IT", { maximumFractionDigits: cifre });
/** 35e9 → "35B", 1.1e12 → "1,1T". */
const parametri = (n) => n >= 1e12 ? `${numero(n / 1e12, 1)}T` : n >= 1e9 ? `${numero(n / 1e9, n < 1e10 ? 1 : 0)}B` : `${numero(n / 1e6, 0)}M`;
const pesa = (b) => b >= 1e12 ? `${numero(b / 1e12, 1)} TB` : `${numero(b / 1e9, b < 1e10 ? 1 : 0)} GB`;
const elencato = (v) => v.length > 1 ? `${v.slice(0, -1).join(", ")} e ${v.at(-1)}` : v[0] || "";
const multimodale = (u) => u.ingressi.some((x) => x !== "testo");
const dimensioni = (u) => u.taglie ? `${parametri(u.taglie[0])}-${parametri(u.taglie[1])}` : u.misure.totali ? parametri(u.misure.totali) : "";

function uscita(u) {
  const prezzo = u.prezzo_in && u.prezzo_out ? `${dollari(u.prezzo_in)} / ${dollari(u.prezzo_out)}` : "";
  const cella = (sopra, sotto) => h("span", {}, sopra, sotto ? h("small", {}, sotto) : "");
  const d = h("details", { class: `uscita r${u.rilievo}`, "data-id": u.id },
    h("summary", {},
      h("span", {}, fBreve.format(data(u.data))),
      h("span", {}, h("span", { class: "nome" }, u.nome), h("small", {}, u.lab)),
      cella(multimodale(u) ? "Multimodale" : "Testo", u.specialita || (u.ragionamento ? "ragionamento" : "")),
      cella(dimensioni(u) || (u.aperto ? "" : "Non dichiarate"), u.taglie ? "" : u.peso && pesa(u.peso)),
      h("span", {}, u.huggingface ? h("a", { class: "aperto", href: u.huggingface, target: "_blank", rel: "noopener" }, "Hugging Face") : u.pagina_assente ? "Non trovato" : "Proprietario"),
      h("span", {}, u.contesto ? migliaia(u.contesto) : ""),
      h("span", {}, prezzo)));
  // I dettagli si costruiscono solo quando servono.
  d.addEventListener("toggle", () => { if (d.open && d.children.length === 1) d.append(dettagli(u)); });
  return d;
}

function dettagli(u) {
  const dato = (nome, v) => v ? h("div", {}, h("dt", {}, nome), h("dd", {}, v)) : "";
  const via = (nome, url) => url ? h("a", { href: url, target: "_blank", rel: "noopener" }, nome) : "";
  const m = u.misure;
  const quanti = u.taglie ? `da ${parametri(u.taglie[0])} a ${parametri(u.taglie[1])}`
    : m.totali ? `${m.contati ? "circa " : ""}${parametri(m.totali)}${m.attivi ? `, di cui ${parametri(m.attivi)} attivi` : ""}`
    : m.attivi ? `${parametri(m.attivi)} attivi, totale non indicato` : u.aperto ? "Non indicati nei cataloghi" : "Non dichiarati";
  return h("div", { class: "dettagli" },
    u.descrizione ? h("p", {}, u.descrizione) : "",
    h("dl", { class: "dati" },
      dato("Tipo", `${multimodale(u) ? "Multimodale" : "Solo testo"}${u.ragionamento ? ", con ragionamento" : ""}`),
      dato("Che cosa legge", multimodale(u) && maiuscola(elencato(u.ingressi))),
      dato("Specializzato in", u.specialita && maiuscola(u.specialita)),
      dato("Architettura", u.moe === true ? "Mixture of Experts" : u.moe === false && "Densa"),
      dato("Parametri", quanti),
      dato("Contesto", u.contesto && `${migliaia(u.contesto)} token`),
      dato("Prezzo per milione di token", u.prezzo_in && u.prezzo_out && `${dollari(u.prezzo_in)} $ in ingresso, ${dollari(u.prezzo_out)} $ in uscita`),
      dato("Licenza", u.licenza),
      dato("Mi piace su Hugging Face", u.gradimento && u.gradimento.toLocaleString("it-IT"))),
    h("div", {}, h("h4", {}, "Dove scaricarlo"), scaricare(u, via)),
    u.varianti.length ? h("div", {}, h("h4", {}, "Versioni"), h("ul", {}, u.varianti.map((v) => h("li", {}, via(v.nome, v.url),
      h("span", {}, [v.parametri && parametri(v.parametri), v.peso && pesa(v.peso)].filter(Boolean).map((x) => ` ${x}`).join(",")))))) : "",
    u.annuncio || u.openrouter ? h("div", { class: "vie" }, via("Annuncio ufficiale", u.annuncio), via("Provalo o usalo via OpenRouter", u.openrouter)) : "",
    u.collegati.length ? h("div", {}, h("h4", {}, "Chi ne parla"), h("ul", {}, u.collegati.map((c) => h("li", {},
      h("a", { href: c.url, target: "_blank", rel: "noopener", onclick: (e) => { if (c.video) { e.preventDefault(); guarda(c); } } }, c.titolo),
      h("span", {}, ` ${c.fonte}${c.video ? " (video)" : ""}, ${fBreve.format(data(c.data))}`))))) : "");
}

function scaricare(u, via) {
  if (!u.aperto) return h("p", {}, `Non si può scaricare: è proprietario e si usa solo online, dall'app o dalle API di ${u.lab}.`);
  if (!u.huggingface) {
    return h("p", {}, "È presentato come modello a pesi aperti, ma non risulta una sua pagina pubblica su Hugging Face. Cercalo su ",
      via("Hugging Face", `https://huggingface.co/models?search=${encodeURIComponent(u.nome)}`), " o su ",
      via("ModelScope", `https://modelscope.cn/models?name=${encodeURIComponent(u.nome)}`), ", controllando chi lo pubblica.");
  }
  const id = u.huggingface.replace("https://huggingface.co/", "");
  const c = u.compressa;
  const quanto = c && c.peso ? `${c.minima ? "la più leggera " : ""}${pesa(c.peso)} in ${c.formato}, ` : "";
  if (c && c.id === id) {
    return h("ul", {}, h("li", {}, via("File GGUF su Hugging Face", u.huggingface),
      h("span", {}, ` ${quanto}per LM Studio, Ollama e llama.cpp`)));
  }
  return h("ul", {},
    h("li", {}, via(`Pesi originali${u.taglie ? ` di ${id.split("/")[1]}` : ""} su Hugging Face`, u.huggingface),
      h("span", {}, `${u.peso ? ` ${pesa(u.peso)}` : ""}${u.con_richiesta ? ", bisogna accettare le condizioni" : ""}`)),
    c ? h("li", {}, via("Versione compressa GGUF", `https://huggingface.co/${c.id}`),
      h("span", {}, ` ${quanto}di ${c.id.split("/")[0]}, per LM Studio, Ollama e llama.cpp`)) : "",
    h("li", {}, via("Tutte le versioni compresse", `https://huggingface.co/models?other=base_model:quantized:${id}`),
      h("span", {}, " pubblicate da chiunque, controlla l'autore")));
}

async function apriUscita(id) {
  Object.assign(scelte, { pesi: "", lab: "" });
  await vai("uscite");
  const d = document.querySelector(`[data-id="${CSS.escape(id)}"]`);
  if (d) { d.open = true; d.scrollIntoView({ block: "center" }); d.firstElementChild.focus({ preventScroll: true }); }
}

/* ---------- fonti ---------- */

function vistaFonti() {
  const esito = h("p", { class: "esito", role: "status" });
  const indirizzo = h("input", { type: "text", required: true, placeholder: "https://www.youtube.com/@canale oppure https://sito.it", spellcheck: "false" });
  const lingua = h("select", {}, h("option", { value: "it" }, "Italiano"), h("option", { value: "en" }, "Inglese"));
  const filtro = h("input", { type: "checkbox" });
  const invia = h("button", { class: "primario" }, "Aggiungi fonte");
  const modulo = h("form", {
    class: "aggiungi",
    onsubmit: async (e) => {
      e.preventDefault();
      invia.disabled = true;
      esito.className = "esito";
      esito.textContent = "Cerco il feed…";
      try {
        const r = await api("/api/fonti/aggiungi", { indirizzo: indirizzo.value, lingua: lingua.value, filtro: filtro.checked });
        fonti = await api("/api/fonti");
        disegna();
        document.querySelector(".esito").textContent = `Aggiunta: ${r.nome}`;
        controlla();
      } catch (x) {
        esito.className = "esito errore";
        esito.textContent = x.message;
        invia.disabled = false;
      }
    },
  },
    h("label", { class: "largo" }, "Canale YouTube, sito o feed RSS", indirizzo),
    h("label", {}, "Lingua", lingua),
    h("label", { class: "spunta" }, filtro, "Tieni solo ciò che parla di AI"),
    invia, esito);
  const parti = [
    h("h1", {}, "Fonti"),
    h("p", { class: "spiega" }, `${fonti.filter((f) => f.attiva).length} fonti attive. Togli la spunta per spegnere una fonte senza perderla.`),
    modulo,
  ];
  const gruppoVista = (f) => f.tipo === "youtube" ? `video-${f.lingua}` : f.gruppo;
  const noti = new Set(GRUPPI.map((g) => g[0]));
  for (const [id, nome] of [...GRUPPI, ["", "Altre"]]) {
    const voci = fonti.filter((f) => id ? gruppoVista(f) === id : !noti.has(gruppoVista(f)));
    if (voci.length) parti.push(h("h2", { class: "giorno" }, nome), h("table", { class: "fonti" }, h("tbody", {}, voci.map(rigaFonte))));
  }
  if (statoAttuale && !statoAttuale.finestra) {
    parti.push(h("p", { class: "altre" }, h("button", {
      type: "button", class: "semplice",
      onclick: prova(async () => { await api("/api/chiudi", {}); document.body.replaceChildren(h("p", { class: "vuoto" }, "Radar AI è chiuso. Puoi chiudere questa scheda.")); }),
    }, "Chiudi Radar AI")));
  }
  return parti;
}

function rigaFonte(f) {
  const stato = !f.attiva ? "Spenta" : f.errore ? h("span", { class: "errore" }, f.errore) : f.ultimo ? `Ultimo contenuto: ${quando(f.ultimo)}` : f.ultimo_ok ? "Funziona, nulla di recente" : "In attesa";
  const togli = f.fissa ? "" : h("button", {
    type: "button", class: "togli",
    onclick: prova(async (e) => {
      if (!e.currentTarget.dataset.sicuro) { e.currentTarget.dataset.sicuro = "1"; e.currentTarget.textContent = "Togli davvero"; return; }
      await api("/api/fonti/togli", { nome: f.nome });
      fonti = await api("/api/fonti");
      const y = $("vista").scrollTop;
      disegna();
      $("vista").scrollTop = y;
    }),
  }, "Togli");
  return h("tr", { class: f.attiva ? "" : "spenta" },
    h("td", {}, h("span", { class: "spunta" },
      f.fissa ? "" : h("input", {
        type: "checkbox", checked: f.attiva, "aria-label": `${f.nome} attiva`,
        onchange: prova(async (e) => {
          await api("/api/fonti/attiva", { nome: f.nome, attiva: e.target.checked });
          fonti = await api("/api/fonti");
          const y = $("vista").scrollTop;
          disegna();
          $("vista").scrollTop = y;
          controlla();
        }),
      }), h("a", { href: f.pagina, target: "_blank", rel: "noopener" }, f.nome))),
    h("td", {}, stato, f.filtro ? h("span", { class: "spenta" }, " (solo AI)") : ""),
    h("td", {}, f.contenuti ?? ""),
    h("td", {}, togli));
}

/* ---------- aggiornamento ---------- */

let statoAttuale = null, timer;
async function controlla() {
  clearTimeout(timer);
  let attesa = 30000;
  try {
    const eraInCorso = statoAttuale?.in_corso;
    const s = statoAttuale = await api("/api/stato");
    argomenti = s.argomenti;
    $("versione").textContent = `Versione ${s.versione}`;
    mostraNuova(s);
    $("aggiorna").disabled = s.in_corso;
    $("aggiornato").textContent = s.in_corso ? `Leggo le fonti: ${s.fatte} di ${s.totali}` : s.ultimo ? `Aggiornato ${quando(s.ultimo)}` : "";
    const cambiato = s.ultimo !== ultimo || (eraInCorso && !s.in_corso);
    ultimo = s.ultimo;
    if (cambiato || !caricato) {
      await caricaTutto();
      // Non ridisegno sotto le mani di chi sta scrivendo o ha aperto un dettaglio.
      const occupato = document.activeElement?.matches("main input, main select") || document.querySelector("details[open]") || document.querySelector("dialog[open]");
      if (occupato) disegnaBarra();
      else { const y = $("vista").scrollTop; disegna(); $("vista").scrollTop = y; }
    }
    if (s.in_corso) attesa = 700;
  } catch {
    if (!installo) $("aggiornato").textContent = "Il programma non risponde. Chiudilo e riaprilo.";
  }
  timer = setTimeout(controlla, attesa);
}
$("aggiorna").addEventListener("click", prova(async () => { await api("/api/aggiorna", {}); await controlla(); }));

/* ---------- nuove versioni del programma ---------- */

let nuova = null;
let installo = false;

// L'avviso compare da solo una volta per versione; il pulsante nella barra resta sempre.
function mostraNuova(s) {
  if (installo) return;
  if (scelte.usata && scelte.usata !== s.versione) avvisa(`Radar AI è aggiornato alla versione ${s.versione}`, true);
  if (scelte.usata !== s.versione) { scelte.usata = s.versione; ricorda(); }
  const cambiata = s.nuova?.versione !== nuova?.versione;
  nuova = s.nuova;
  $("nuova").hidden = !nuova;
  if (!nuova) { $("novita").hidden = true; return; }
  $("nuova").textContent = `Passa alla ${nuova.versione}`;
  if (!cambiata) return;
  $("novita-titolo").textContent = `È uscita la versione ${nuova.versione}`;
  testoNuova();
  $("novita-ora").hidden = !nuova.installabile;
  $("novita-pagina").href = nuova.pagina;
  $("novita-pagina").textContent = nuova.installabile ? "Che cosa cambia" : "Scaricala da GitHub";
  $("novita").hidden = scelte.rimandata === nuova.versione;
}
function testoNuova() {
  $("novita-testo").classList.remove("errore");
  $("novita-testo").textContent = nuova.installabile
    ? `Stai usando la ${statoAttuale.versione}. L'aggiornamento dura qualche secondo, poi Radar AI si riapre da solo. Salvati e fonti restano come sono.`
    : `Stai usando la ${statoAttuale.versione}.`;
}
$("nuova").addEventListener("click", () => { testoNuova(); $("novita").hidden = false; (nuova.installabile ? $("novita-ora") : $("novita-pagina")).focus(); });
$("novita-dopo").addEventListener("click", () => { scelte.rimandata = nuova.versione; ricorda(); $("novita").hidden = true; $("nuova").focus(); });
$("novita-ora").addEventListener("click", async () => {
  const [ora, dopo, testo] = [$("novita-ora"), $("novita-dopo"), $("novita-testo")];
  const prima = statoAttuale.versione;
  installo = ora.disabled = dopo.disabled = true;
  testo.classList.remove("errore");
  testo.textContent = "Scarico e controllo la versione nuova…";
  try {
    await api("/api/programma/aggiorna", {});
    testo.textContent = "Fatto: Radar AI si riapre.";
    // Nella finestra il programma si chiude qui; nel browser la pagina aspetta la versione nuova.
    for (let i = 0; i < 60; i++) {
      await new Promise((r) => setTimeout(r, 1000));
      const s = await fetch("/api/stato", { signal: AbortSignal.timeout(3000) }).then((r) => r.json()).catch(() => null);
      if (s && s.versione !== prima) return location.reload();
    }
    throw new Error("Radar AI non si è riaperto: aprilo tu.");
  } catch (e) {
    testo.classList.add("errore");
    testo.textContent = e.message;
    installo = ora.disabled = dopo.disabled = false;
  }
});

const scuro = matchMedia("(prefers-color-scheme: dark)");
function applicaTema() {
  document.documentElement.dataset.tema = scelte.tema === "auto" ? (scuro.matches ? "scuro" : "chiaro") : scelte.tema;
}
if (![...$("tema").options].some((o) => o.value === scelte.tema)) scelte.tema = "auto";
$("tema").value = scelte.tema;
$("tema").addEventListener("change", (e) => { scelte.tema = e.target.value; ricorda(); applicaTema(); });
scuro.addEventListener("change", applicaTema);
applicaTema();

document.addEventListener("keydown", (e) => {
  if (e.key === "/" && !e.target.matches("input, select, textarea") && $("cerca")) { e.preventDefault(); $("cerca").focus(); }
});

controlla();
