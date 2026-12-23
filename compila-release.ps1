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

& (Join-Path $PSScriptRoot 'licenze.ps1') -File (Join-Path $uscita 'LICENZE-TERZE-PARTI.txt')

$impronte = foreach ($f in 'RadarAI.exe', 'LICENZE-TERZE-PARTI.txt') { "$((Get-FileHash (Join-Path $uscita $f)).Hash.ToLower())  $f" }
[IO.File]::WriteAllText((Join-Path $uscita 'SHA256SUMS.txt'), ($impronte -join "`n") + "`n")
Get-ChildItem $uscita | Select-Object Name, Length
