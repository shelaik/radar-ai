# Prepara i file da pubblicare nella cartella "pubblicazione":
# l'eseguibile, le licenze delle librerie che contiene e le impronte SHA256.
$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

# Senza questo, nell'eseguibile finirebbero i percorsi del PC su cui è compilato, nome utente compreso.
$cargo = if ($env:CARGO_HOME) { $env:CARGO_HOME } else { Join-Path $env:USERPROFILE '.cargo' }
$rustup = if ($env:RUSTUP_HOME) { $env:RUSTUP_HOME } else { Join-Path $env:USERPROFILE '.rustup' }
$env:CARGO_ENCODED_RUSTFLAGS = @(
    "--remap-path-prefix=$cargo=cargo"
    "--remap-path-prefix=$rustup=rustup"
    "--remap-path-prefix=$PSScriptRoot=radar-ai"
    '-Clink-arg=/PDBALTPATH:RadarAI.pdb'
) -join [char]0x1f

cargo test
if ($LASTEXITCODE) { throw 'Le prove non sono passate' }
cargo build --release
if ($LASTEXITCODE) { throw 'Compilazione non riuscita' }

$exe = Join-Path $PSScriptRoot 'target\release\RadarAI.exe'
$contenuto = [Text.Encoding]::GetEncoding(28591).GetString([IO.File]::ReadAllBytes($exe))
foreach ($p in $cargo, $rustup, $PSScriptRoot) {
    if ($contenuto.IndexOf($p, [StringComparison]::OrdinalIgnoreCase) -ge 0) { throw "Nell'eseguibile c'è ancora il percorso $p" }
}

$uscita = Join-Path $PSScriptRoot 'pubblicazione'
New-Item -ItemType Directory -Force $uscita | Out-Null
Copy-Item $exe $uscita -Force

# Una sola copia di ogni testo di licenza, con davanti le librerie che la usano.
$testi = [ordered]@{}
$senza = @()
foreach ($riga in (cargo tree -e normal --prefix none -f '{p}|{l}' | Sort-Object -Unique)) {
    if ($riga -notmatch '^(\S+) v(\S+).*\|(.*?)( \(\*\))?$' -or $Matches[1] -eq 'radar-ai') { continue }
    $nome = "$($Matches[1]) $($Matches[2]) ($($Matches[3]))"
    $cartella = Get-Item (Join-Path $cargo "registry\src\*\$($Matches[1])-$($Matches[2])") -ErrorAction SilentlyContinue | Select-Object -First 1
    $file = @(if ($cartella) { Get-ChildItem $cartella.FullName -File | Where-Object Name -match '^(LICEN[CS]E|COPYING|NOTICE|UNLICENSE)' })
    if (-not $file) { $senza += $nome }
    foreach ($f in $file) {
        $testo = [IO.File]::ReadAllText($f.FullName).Replace("`r`n", "`n").Trim()
        if (-not $testi.Contains($testo)) { $testi[$testo] = @() }
        if ($testi[$testo] -notcontains $nome) { $testi[$testo] += $nome }
    }
}
$webview = [IO.File]::ReadAllText((Join-Path $PSScriptRoot 'risorse\licenza-webview2.txt')).Replace("`r`n", "`n").Trim()
$testi[$webview] = @('WebView2Loader, di Microsoft (compreso in webview2-com-sys)')
$riga = '=' * 78
$licenze = "Radar AI contiene le librerie elencate qui, ognuna con la propria licenza.`nComprende anche SQLite, di pubblico dominio.`n"
if ($senza) { $licenze += "`nSenza un file di licenza nel pacchetto, vale quella indicata:`n  " + ($senza -join "`n  ") + "`n" }
foreach ($t in $testi.Keys) { $licenze += "`n$riga`n" + ($testi[$t] -join "`n") + "`n$riga`n`n$t`n" }
[IO.File]::WriteAllText((Join-Path $uscita 'LICENZE-TERZE-PARTI.txt'), $licenze)

$impronte = foreach ($f in 'RadarAI.exe', 'LICENZE-TERZE-PARTI.txt') { "$((Get-FileHash (Join-Path $uscita $f)).Hash.ToLower())  $f" }
[IO.File]::WriteAllText((Join-Path $uscita 'SHA256SUMS.txt'), ($impronte -join "`n") + "`n")
Get-ChildItem $uscita | Select-Object Name, Length
