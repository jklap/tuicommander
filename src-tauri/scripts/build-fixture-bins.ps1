$ErrorActionPreference = 'Stop'
# A partition that runs a prebuilt nextest archive has no toolchain: verify the
# executables the archive carries and stop (same contract as build-fixture-bins.sh).
if ($env:TUIC_PREBUILT_FIXTURE_DIR) {
    foreach ($fixture in 'tuic-acp-fixture-agent', 'tuic-mcp-fixture-server') {
        $path = Join-Path $env:TUIC_PREBUILT_FIXTURE_DIR "$fixture.exe"
        if (-not (Test-Path -PathType Leaf $path)) {
            [Console]::Error.WriteLine("Missing executable fixture: $path")
            exit 1
        }
    }
    exit 0
}
# CI must include workspace dev-dependency unification, not just the test profile.
if ($env:TUIC_FIXTURE_FEATURES) {
    $cargoArgs = @('test', '--workspace', '--no-run', '--features', $env:TUIC_FIXTURE_FEATURES)
} else {
    $cargoArgs = @('build', '--profile', 'test', '--no-default-features', '--features', 'test-fixtures',
        '--bin', 'tuic-acp-fixture-agent', '--bin', 'tuic-mcp-fixture-server')
}
# llvm-cov passes its target directory only to nextest. Its profile output
# identifies the same artifact root without guessing a target directory name.
if ($env:CARGO_LLVM_COV -eq '1') {
    if (-not $env:LLVM_PROFILE_FILE) { throw 'llvm-cov must provide its profile output path' }
    $cargoArgs += @('--target-dir', (Split-Path -Parent $env:LLVM_PROFILE_FILE))
}
# Cargo 1.100 changed the intermediate build-directory layout and documents that
# tools must read artifact paths from its JSON messages. fixture-bin-env.py turns
# the fixtures' `compiler-artifact` messages into NEXTEST_ENV entries.
$cargoArgs += @('--message-format', 'json-render-diagnostics')
$json = [System.IO.Path]::GetTempFileName()
try {
    cargo @cargoArgs | Out-File -FilePath $json -Encoding utf8
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
    python (Join-Path $PSScriptRoot 'fixture-bin-env.py') $json
    if ($LASTEXITCODE -ne 0) { exit $LASTEXITCODE }
} finally {
    Remove-Item -LiteralPath $json -Force -ErrorAction SilentlyContinue
}
