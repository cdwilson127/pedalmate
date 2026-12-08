$ErrorActionPreference = 'Stop'
$root = 'C:\pedalmate-art\rider'
$bl = 'C:\Program Files\Blender Foundation\Blender 5.2\blender.exe'
& $bl -b --factory-startup --command extension install-file -r user_default -e "$root\dl\mpfb-2.0.18-ext.zip" 2>&1 | Select-Object -Last 5
$ud = "$env:APPDATA\Blender Foundation\Blender\5.2\extensions\.user\user_default\mpfb\data"
New-Item -ItemType Directory -Force $ud | Out-Null
Copy-Item -Recurse -Force "$root\dl\system_assets\*" $ud
Get-ChildItem $ud | Format-Table Name
# Licence line of every asset file in the pack.
Get-ChildItem "$root\dl\system_assets" -Recurse -Include *.mhclo, *.mhmat, *.proxy, *.mhpxy |
  ForEach-Object { $l = Select-String -Path $_.FullName -Pattern '^\s*licen[cs]e' -List; "$($_.Directory.Name)/$($_.Name)`t$($l.Line)" } |
  Out-File -Encoding utf8 "$root\licences.tsv"
Get-Content "$root\licences.tsv" | Measure-Object -Line
Get-Content "$root\licences.tsv" | ForEach-Object { ($_ -split "`t")[1] } | Group-Object | Format-Table Count, Name
