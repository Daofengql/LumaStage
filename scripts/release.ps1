$ErrorActionPreference = 'Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    pnpm --dir ui install --frozen-lockfile
    if ($LASTEXITCODE) { throw 'pnpm install failed' }
    pnpm --dir ui typecheck
    if ($LASTEXITCODE) { throw 'UI type checking failed' }
    pnpm --dir ui build
    if ($LASTEXITCODE) { throw 'UI build failed' }
    $trackingTests = (Get-ChildItem -Path 'ui/tests/*.test.mjs' -File).FullName
    if (-not $trackingTests) { throw 'Tracking tests missing' }
    node --test $trackingTests
    if ($LASTEXITCODE) { throw 'Tracking tests failed' }
    cargo test --workspace --locked
    if ($LASTEXITCODE) { throw 'Tests failed' }
    cargo build --release --workspace --locked
    if ($LASTEXITCODE) { throw 'Build failed' }
    python scripts/distribute.py
    if ($LASTEXITCODE) { throw 'Distribution packaging failed' }
} finally { Pop-Location }
