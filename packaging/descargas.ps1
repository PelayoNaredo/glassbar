# Descargas de cada versión publicada (el dato lo da GitHub). Para revisarlo en cada lanzamiento:
#   powershell -File packaging\descargas.ps1
# Usa la API pública sin token (60 consultas por hora).
$ErrorActionPreference = 'Stop'
$rels = Invoke-RestMethod 'https://api.github.com/repos/PelayoNaredo/glassbar/releases?per_page=100' -Headers @{ 'User-Agent' = 'glassbar-descargas' }
$total = 0
$rels | ForEach-Object {
    $n = ($_.assets | Measure-Object -Property download_count -Sum).Sum
    if (-not $n) { $n = 0 }
    $total += $n
    [pscustomobject]@{ Version = $_.tag_name; Fecha = ([datetime]$_.published_at).ToString('yyyy-MM-dd'); Descargas = $n; Previa = $_.prerelease }
} | Format-Table -AutoSize
"Total: $total"
