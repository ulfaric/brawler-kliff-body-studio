$ErrorActionPreference = "Stop"

$repoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
$docFiles = @()
$docFiles += Join-Path $repoRoot "AGENTS.md"
$docFiles += Get-ChildItem (Join-Path $repoRoot ".agents\project") -Recurse -File -Filter "*.md" | Select-Object -ExpandProperty FullName

# Patterns that identify repo-relative file paths in backticks
$pathPattern = '`((?:src-tauri|frontend|scripts|\.agents)/[A-Za-z0-9_./-]+)`'
$missing = @()
$checked = 0

foreach ($file in $docFiles) {
    $content = Get-Content -LiteralPath $file -Raw
    $matches = [regex]::Matches($content, $pathPattern)
    foreach ($m in $matches) {
        $rel = $m.Groups[1].Value
        if ($rel.Contains("*") -or $rel.Contains("<") -or $rel.EndsWith("/")) { continue }
        # Skip build output paths that only exist after running a release build
        if ($rel.StartsWith("src-tauri/target/")) { continue }
        $checked++
        $full = Join-Path $repoRoot ($rel -replace "/", "\")
        if (-not (Test-Path -LiteralPath $full)) {
            $missing += "$([System.IO.Path]::GetFileName($file)): missing $rel"
        }
    }
}

if ($missing.Count -gt 0) {
    Write-Host "PACK CHECK FAILED:" -ForegroundColor Red
    $missing | ForEach-Object { Write-Host "  - $_" -ForegroundColor Red }
    exit 1
}

Write-Host "check-pack: OK ($checked repo path references verified across $($docFiles.Count) files)" -ForegroundColor Green
exit 0
