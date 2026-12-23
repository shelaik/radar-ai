# Scrive LICENZE-TERZE-PARTI.txt: tutto il codice di altri che finisce nell'eseguibile, con i testi completi.
# Se di una libreria non trova il testo si ferma, così la release non esce incompleta.
param([Parameter(Mandatory)][string]$File)
$ErrorActionPreference = 'Stop'
$File = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($File)
Set-Location $PSScriptRoot
$cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
$raccolti = Join-Path $PSScriptRoot 'risorse\licenze'

# Una sola copia di ogni testo, con davanti le librerie che la usano.
$testi = [ordered]@{}
function Add-Testo($testo, $nome) {
    $testo = $testo.Replace("`r`n", "`n").Trim()
    if (-not $testi.Contains($testo)) { $testi[$testo] = @() }
    if ($testi[$testo] -notcontains $nome) { $testi[$testo] += $nome }
}

# Librerie i cui pacchetti non contengono il testo: è in risorse/licenze, preso dai loro repository.
$fuori = @{
    'alloc-stdlib' = 'alloc-stdlib.txt'
    'webview2-com' = 'webview2-com.txt'; 'webview2-com-macros' = 'webview2-com.txt'; 'webview2-com-sys' = 'webview2-com.txt'
}
$albero = cargo tree -e normal --prefix none -f '{p}|{l}'
if ($LASTEXITCODE) { throw 'Elenco delle librerie non riuscito' }
$quante = 0
foreach ($riga in ($albero | ForEach-Object { $_ -replace ' \(\*\)$' } | Sort-Object -Unique)) {
    if ($riga -notmatch '^(\S+) v(\S+).*\|(.*)$') { throw "Riga non riconosciuta: $riga" }
    $libreria, $versione, $licenza = $Matches[1..3]
    if ($libreria -eq 'radar-ai') { continue }
    $quante++
    $nome = "$libreria $versione ($licenza)"
    $cartella = Get-Item (Join-Path $cargo "registry\src\*\$libreria-$versione") -ErrorAction SilentlyContinue | Select-Object -First 1
    $trovati = @(if ($cartella) {
        Get-ChildItem $cartella.FullName -File -Recurse |
            Where-Object { $_.Name -match '^(LICEN[CS]E|COPYING|COPYRIGHT|NOTICE|UNLICENSE)' -and $_.Extension -ne '.rs' } | ForEach-Object FullName
    })
    if (-not $trovati -and $fuori[$libreria]) { $trovati = @(Join-Path $raccolti $fuori[$libreria]) }
    if (-not $trovati) { throw "Manca il testo della licenza di $nome" }
    foreach ($f in $trovati) { Add-Testo ([IO.File]::ReadAllText($f)) $nome }
}

# La libreria standard di Rust e le librerie che contiene su Windows, dal documento che accompagna il compilatore.
$rust = (rustc -V) -replace '^rustc (\S+).*', '$1'
$radice = rustc --print sysroot
Add-Testo ([IO.File]::ReadAllText((Join-Path $raccolti 'rust.txt'))) "Libreria standard di Rust $rust (MIT OR Apache-2.0)"
Add-Testo ([IO.File]::ReadAllText((Join-Path $raccolti 'compiler-builtins.txt'))) "compiler-builtins, nella libreria standard di Rust $rust (MIT AND Apache-2.0 WITH LLVM-exception)"
$documento = [IO.File]::ReadAllText((Join-Path $radice 'share\doc\rust\COPYRIGHT-library.html'))
$latin1 = [Text.Encoding]::GetEncoding(28591)
foreach ($libreria in 'cfg-if', 'hashbrown', 'rustc-demangle', 'windows-link') {
    $voci = @([regex]::Matches($documento, "(?s)<h3>[^<]*\b$libreria-(\d[^<]*)</h3>(.*?)(?=<h3>|`$)"))
    if ($voci.Count -gt 1) {
        # Il documento cita anche versioni usate solo per compilare: vale quella scritta nella libreria vera.
        $rlib = Get-Item (Join-Path $radice "lib\rustlib\x86_64-pc-windows-msvc\lib\lib$($libreria.Replace('-', '_'))-*.rlib")
        $dentro = $latin1.GetString([IO.File]::ReadAllBytes($rlib.FullName))
        $voci = @($voci | Where-Object { $dentro.Contains("$libreria-$($_.Groups[1].Value)\") -or $dentro.Contains("$libreria-$($_.Groups[1].Value)/") })
    }
    if ($voci.Count -ne 1) { throw "Versione di $libreria nella libreria standard non riconosciuta" }
    $licenza = [regex]::Match($voci[0].Value, '<b>License:</b> ([^<]+)').Groups[1].Value.Trim()
    $avvisi = [regex]::Matches($voci[0].Value, '(?s)<pre>(.*?)</pre>')
    if (-not $avvisi.Count) { throw "Manca il testo della licenza di $libreria nella libreria standard" }
    foreach ($a in $avvisi) {
        Add-Testo ([Net.WebUtility]::HtmlDecode($a.Groups[1].Value)) "$libreria $($voci[0].Groups[1].Value), nella libreria standard di Rust ($licenza)"
    }
}

Add-Testo ([IO.File]::ReadAllText((Join-Path $raccolti 'webview2-loader.txt'))) 'WebView2Loader, di Microsoft (compreso in webview2-com-sys)'

$riga = '=' * 78
$licenze = @"
Radar AI contiene codice di altri: $quante librerie, la libreria standard di Rust
e il caricatore WebView2 di Microsoft. Ognuno ha la propria licenza, riportata qui
sotto. Dove le licenze sono unite da OR se ne può scegliere una.
Comprende anche SQLite, di pubblico dominio (https://sqlite.org/copyright.html),
e il runtime C/C++ di Microsoft, incluso secondo la licenza di Visual Studio.

"@.Replace("`r`n", "`n")
foreach ($t in $testi.Keys) { $licenze += "`n$riga`n" + ($testi[$t] -join "`n") + "`n$riga`n`n$t`n" }
[IO.File]::WriteAllText($File, $licenze)
"$quante librerie, $($testi.Count) testi di licenza"
