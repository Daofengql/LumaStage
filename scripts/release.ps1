$ErrorActionPreference = 'Stop'
Push-Location (Split-Path -Parent $PSScriptRoot)
try {
    pnpm --dir ui install --frozen-lockfile
    if ($LASTEXITCODE) { throw 'pnpm install failed' }
    pnpm --dir ui build
    if ($LASTEXITCODE) { throw 'UI build failed' }
    cargo test --workspace --locked
    if ($LASTEXITCODE) { throw 'Tests failed' }
    cargo build --release --workspace --locked
    if ($LASTEXITCODE) { throw 'Build failed' }
    New-Item -ItemType Directory -Path release -Force | Out-Null
    Copy-Item -LiteralPath target/release/LumaStage.exe -Destination release/LumaStage.exe

    # A public checkout builds a standalone executable without any model files.
    if (Test-Path -LiteralPath assets/avatar.json) {
        $manifest = Get-Content -LiteralPath assets/avatar.json -Encoding utf8 -Raw | ConvertFrom-Json
        python scripts/package.py
        if ($LASTEXITCODE) { throw 'Package failed' }
        $model = Join-Path 'release/models' ($manifest.name + '.avatar')
        $p = Start-Process -FilePath .\release\LumaStage.exe -ArgumentList "--model `"$model`" --verify-dir target/verify" -WindowStyle Hidden -Wait -PassThru
        if ($p.ExitCode) { throw 'Render verification failed' }
        Get-Content target/verify/verify_audit.json
    }
} finally { Pop-Location }
