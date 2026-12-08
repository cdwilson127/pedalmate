# One-off setup on SimRig: MPFB 2.0.18 (from its GitHub tag) as a Blender
# extension, and the MakeHuman system assets pack (CC0).
$ErrorActionPreference = 'Stop'
$root = 'C:\pedalmate-art\rider'
New-Item -ItemType Directory -Force "$root\dl", "$root\logs", "$root\out", "$root\tools" | Out-Null
$ProgressPreference = 'SilentlyContinue'
$src = "$root\dl\mpfb2-2.0.18.zip"
if (!(Test-Path $src)) { Invoke-WebRequest https://codeload.github.com/makehumancommunity/mpfb2/zip/refs/tags/v2.0.18 -OutFile $src }
$pack = "$root\dl\makehuman_system_assets_cc0.zip"
if (!(Test-Path $pack)) { Invoke-WebRequest https://files.makehumancommunity.org/asset_packs/makehuman_system_assets/makehuman_system_assets_cc0.zip -OutFile $pack }
Get-FileHash $src, $pack -Algorithm SHA256 | Format-List Path, Hash
# Make the extension zip from src/mpfb.
$x = "$root\dl\mpfb2-src"
if (!(Test-Path $x)) { Expand-Archive $src $x }
$mp = Get-ChildItem $x -Directory | Select-Object -First 1
$ext = "$root\dl\mpfb-2.0.18-ext.zip"
if (!(Test-Path $ext)) { Compress-Archive "$($mp.FullName)\src\mpfb\*" $ext }
$px = "$root\dl\system_assets"
if (!(Test-Path $px)) { Expand-Archive $pack $px }
Get-ChildItem $px | Format-Table Name
"ok"
