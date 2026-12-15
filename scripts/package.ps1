# Construit claude-hub en release et crée un zip portable dans dist/.
# Usage : powershell -NoProfile -File scripts/package.ps1
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

# Chemins de compilation anonymisés : l'exe ne contient ni le nom d'utilisateur ni le dossier du projet.
$env:RUSTFLAGS = "--remap-path-prefix=$($env:USERPROFILE)=~ --remap-path-prefix=$root=claude-hub"
cargo build --release
if ($LASTEXITCODE -ne 0) { throw "cargo build --release a échoué" }
$env:RUSTFLAGS = $null
$leak = Select-String -Path target\release\claude-hub.exe -Pattern ([regex]::Escape($env:USERNAME)) -SimpleMatch -Quiet
if ($leak) { throw "l'exe contient encore le nom d'utilisateur : paquet annulé" }

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(.+)"' | Select-Object -First 1).Matches.Groups[1].Value
$dist = Join-Path $root 'dist'
$stage = Join-Path $dist "claude-hub-$version"
if (Test-Path $stage) { Remove-Item -Recurse -Force $stage }
New-Item -ItemType Directory -Force $stage | Out-Null

Copy-Item target\release\claude-hub.exe $stage
@"
claude-hub $version
====================

Application portable : aucun installateur. Lancez claude-hub.exe.

- Données : %APPDATA%\claude-hub (comptes, presets, config.toml).
- Chaque compte Claude a son propre dossier CLAUDE_CONFIG_DIR dans %APPDATA%\claude-hub\accounts.
- Prérequis : Claude Code installé (claude.exe dans le PATH), Windows 10 1809 ou plus récent.
- L'app ne lit ni ne stocke vos identifiants : la connexion se fait avec /login dans Claude Code.

Raccourcis : Ctrl+N nouvelle session, Ctrl+K palette, Ctrl+Maj+H historique,
Ctrl+Maj+D diff, Ctrl+Maj+Entrée envoi groupé, Ctrl+Maj+B / Ctrl+Maj+J panneaux.
"@ | Set-Content -Encoding utf8 (Join-Path $stage 'LISEZMOI.txt')

$zip = Join-Path $dist "claude-hub-$version.zip"
if (Test-Path $zip) { Remove-Item -Force $zip }
Compress-Archive -Path "$stage\*" -DestinationPath $zip
Write-Host "Paquet : $zip ($([math]::Round((Get-Item $zip).Length / 1MB, 1)) Mo)"
