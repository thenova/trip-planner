# Builds the program and then dist\TripPlanner-Setup-<version>.exe (needs Inno Setup 6).
$ErrorActionPreference = 'Stop'
$root = Split-Path $PSScriptRoot
$compiler = @("$env:LOCALAPPDATA\Programs", ${env:ProgramFiles(x86)}, $env:ProgramFiles) |
    ForEach-Object { "$_\Inno Setup 6\ISCC.exe" } |
    Where-Object { Test-Path $_ } | Select-Object -First 1
if (-not $compiler) { throw 'Inno Setup 6 not found: winget install JRSoftware.InnoSetup' }

cargo build --release --manifest-path "$root\Cargo.toml"
if ($LASTEXITCODE) { throw 'The build failed.' }
$version = (Select-String -Path "$root\Cargo.toml" -Pattern '^version\s*=\s*"(.+)"').Matches[0].Groups[1].Value
& $compiler /Qp "/DAppVersion=$version" "$PSScriptRoot\trip-planner.iss"
if ($LASTEXITCODE) { throw 'The installer could not be built.' }
