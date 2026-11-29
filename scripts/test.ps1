[CmdletBinding()]
param()

$ErrorActionPreference = 'Stop'

# Rust unit tests only (pure logic in the lib crate; launches no app). Reuses qq_codex toolchain.
# Release profile + tauri/custom-protocol feature = same dependency artifacts as build.ps1, so
# nothing gets compiled twice.
# env.ps1 is looked up 2 and 3 levels up (qq_codex/scripts).
$EnvScript = @(
    (Join-Path $PSScriptRoot '..\..\..\qq_codex\scripts\env.ps1'),
    (Join-Path $PSScriptRoot '..\..\qq_codex\scripts\env.ps1')
) | Where-Object { Test-Path -LiteralPath $_ -PathType Leaf } | Select-Object -First 1
if (-not $EnvScript) {
    throw 'env.ps1 not found (looked 2 and 3 levels up for qq_codex/scripts)'
}
. $EnvScript -RequireRust -RequireBuildTools

$TestRoot = [System.IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
$env:CARGO_TARGET_DIR = Join-Path $TestRoot 'src-tauri\target'

$cargo = Join-Path (Join-Path $CargoHome 'bin') 'cargo.exe'
$TestLog = Join-Path $TestRoot 'test-rust.log'
# cmd /c does the redirection: PowerShell 5.1 turns native stderr lines into terminating errors under Stop
$CmdLine = 'cd /d "' + $TestRoot + '" && "' + $cargo + '" test --release --lib --features tauri/custom-protocol --manifest-path "' + (Join-Path $TestRoot 'src-tauri\Cargo.toml') + '" > "' + $TestLog + '" 2>&1'
cmd /c $CmdLine
$TestExit = $LASTEXITCODE
if (Test-Path -LiteralPath $TestLog -PathType Leaf) {
    Get-Content -LiteralPath $TestLog -Encoding UTF8 -Tail 60
}
if ($TestExit -ne 0) {
    Write-Host "TEST_FAIL exit=$TestExit"
    exit $TestExit
}
Write-Host 'TEST_OK'
exit 0
