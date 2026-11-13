# Збирає Opti 3 (Rust) і кладе Opti3.exe поруч із цим скриптом.
# Usage:  powershell -ExecutionPolicy Bypass -File build3.ps1 [-NoTests]
#
# Лінкер MinGW не вміє шляхів із не-ASCII символами (тека «Своє»), тому проміжні
# файли збірки лежать у %LOCALAPPDATA%\opti-build, а не всередині проєкту.
param([switch]$NoTests)

$ErrorActionPreference = "Stop"
$root = $PSScriptRoot
$env:CARGO_TARGET_DIR = Join-Path $env:LOCALAPPDATA "opti-build"

Push-Location $root
try {
    if (-not $NoTests) {
        Write-Host "Tests..."
        cargo test --workspace --quiet
        if ($LASTEXITCODE -ne 0) { throw "Tests failed - build aborted" }
        cargo clippy --workspace --all-targets --quiet -- -D warnings
        if ($LASTEXITCODE -ne 0) { throw "Clippy found problems - build aborted" }
    }
    Write-Host "Building Opti3.exe..."
    cargo build --release -p opti-app
    if ($LASTEXITCODE -ne 0) { throw "Build failed" }
} finally {
    Pop-Location
}

$target = Join-Path $root "Opti3.exe"
if (Test-Path $target) {
    # Запущений exe заблоковано, але його можна перейменувати.
    try { [IO.File]::OpenWrite($target).Close() }
    catch {
        & $target --quit
        Start-Sleep -Milliseconds 800
    }
}
Copy-Item (Join-Path $env:CARGO_TARGET_DIR "release\Opti.exe") $target -Force
$exe = Get-Item $target
Write-Host ("Done: {0} ({1:N1} MB)" -f $exe.FullName, ($exe.Length / 1MB))
