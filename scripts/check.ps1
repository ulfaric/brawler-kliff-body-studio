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
$checkFrontend = Join-Path $PSScriptRoot "check-frontend.mjs"
node $checkFrontend --self-test
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
node $checkFrontend
if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }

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
