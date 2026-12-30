$ErrorActionPreference = "Stop"

$repoRoot = Resolve-Path (Join-Path $PSScriptRoot "..")
$manifest = Join-Path $repoRoot "src-tauri\Cargo.toml"

Write-Host "==> 1/6 Pack reference check" -ForegroundColor Cyan
& (Join-Path $PSScriptRoot "check-pack.ps1")
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "==> 2/6 Zero-asset & portability repo check" -ForegroundColor Cyan
$bannedExts = @(".pac", ".pab", ".pabc", ".dds", ".paz", ".pamt", ".prefab", ".app_xml", ".pac_xml", ".prefabdata_xml")
$tracked = git -C $repoRoot ls-files
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
$badFiles = @()
foreach ($f in $tracked) {
    foreach ($ext in $bannedExts) {
        if ($f.ToLowerInvariant().EndsWith($ext)) {
            $badFiles += $f
        }
    }
}
if ($badFiles.Count -gt 0) {
    Write-Host "Banned game asset files tracked in git:" -ForegroundColor Red
    $badFiles | ForEach-Object { Write-Host "  - $_" -ForegroundColor Red }
    exit 1
}

$sourceTargets = @(
    (Join-Path $repoRoot "src-tauri\src"),
    (Join-Path $repoRoot "frontend")
)
$hardcodedHits = Select-String -Path (Get-ChildItem -Path $sourceTargets -Recurse -File | Select-Object -ExpandProperty FullName) -Pattern "E:\\\\DMM|E:\\DMM|E:/DMM|C:\\Users\\ryf05|C:/Users/ryf05" -ErrorAction SilentlyContinue
if ($hardcodedHits) {
    Write-Host "Hardcoded host paths found in app source:" -ForegroundColor Red
    $hardcodedHits | ForEach-Object { Write-Host "  - $($_.Path):$($_.LineNumber): $($_.Line.Trim())" -ForegroundColor Red }
    exit 1
}
Write-Host "zero-asset & portability: OK" -ForegroundColor Green

Write-Host "==> 3/6 Frontend IPC-parity & safety check" -ForegroundColor Cyan
$indexHtml = Join-Path $repoRoot "frontend\index.html"
$libRs = Join-Path $repoRoot "src-tauri\src\lib.rs"
$htmlRaw = Get-Content -Raw -Path $indexHtml
$scriptMatch = [regex]::Match($htmlRaw, '(?s)<script>(.*?)</script>')
if (-not $scriptMatch.Success) {
    Write-Host "Could not find inline <script> block in frontend/index.html" -ForegroundColor Red
    exit 1
}
$jsCode = $scriptMatch.Groups[1].Value
$tmpJs = Join-Path ([System.IO.Path]::GetTempPath()) ("bk_studio_fe_check_" + [guid]::NewGuid().ToString("N") + ".js")
try {
    [System.IO.File]::WriteAllText($tmpJs, $jsCode, (New-Object System.Text.UTF8Encoding($false)))
    node --check $tmpJs
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
} finally {
    if (Test-Path $tmpJs) { Remove-Item -Force $tmpJs -ErrorAction SilentlyContinue }
}

$feCmds = [System.Collections.Generic.HashSet[string]]::new()
foreach ($m in [regex]::Matches($jsCode, "invoke\(\s*'([^']+)'")) {
    [void]$feCmds.Add($m.Groups[1].Value)
}
$libRaw = Get-Content -Raw -Path $libRs
$handlerMatch = [regex]::Match($libRaw, '(?s)generate_handler!\[(.*?)\]')
if (-not $handlerMatch.Success) {
    Write-Host "Could not find generate_handler![...] in src-tauri/src/lib.rs" -ForegroundColor Red
    exit 1
}
$beCmds = [System.Collections.Generic.HashSet[string]]::new()
foreach ($m in [regex]::Matches($handlerMatch.Groups[1].Value, '([A-Za-z_][A-Za-z0-9_]*)')) {
    [void]$beCmds.Add($m.Groups[1].Value)
}
$missingInBe = @($feCmds | Where-Object { -not $beCmds.Contains($_) } | Sort-Object)
$missingInFe = @($beCmds | Where-Object { -not $feCmds.Contains($_) } | Sort-Object)
if ($missingInBe.Count -gt 0 -or $missingInFe.Count -gt 0) {
    Write-Host "Frontend/backend IPC command mismatch:" -ForegroundColor Red
    if ($missingInBe.Count -gt 0) { Write-Host "  Missing in lib.rs: $($missingInBe -join ', ')" -ForegroundColor Red }
    if ($missingInFe.Count -gt 0) { Write-Host "  Unused in frontend: $($missingInFe -join ', ')" -ForegroundColor Red }
    exit 1
}

$bannedFeHits = Select-String -Path $indexHtml -Pattern '\balert\s*\(|\bconfirm\s*\(|\bprompt\s*\(|muskan|muscan' -ErrorAction SilentlyContinue
if ($bannedFeHits) {
    Write-Host "Banned patterns found in frontend/index.html:" -ForegroundColor Red
    $bannedFeHits | ForEach-Object { Write-Host "  - $($_.Path):$($_.LineNumber): $($_.Line.Trim())" -ForegroundColor Red }
    exit 1
}
Write-Host "frontend IPC-parity & safety: OK ($($feCmds.Count) commands matched, node --check passed)" -ForegroundColor Green

Write-Host "==> 4/6 cargo fmt --check" -ForegroundColor Cyan
cargo fmt --manifest-path $manifest --check
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "==> 5/6 cargo clippy" -ForegroundColor Cyan
cargo clippy --manifest-path $manifest --all-targets -- -D warnings
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "==> 6/6 cargo test" -ForegroundColor Cyan
cargo test --manifest-path $manifest
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

Write-Host "check.ps1: ALL PASSED" -ForegroundColor Green
exit 0
