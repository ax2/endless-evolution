# Run from the repository. EE_RUST_BIN can point to an existing toolchain's bin.
$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
Set-Location -LiteralPath $root
$env:CARGO_TARGET_DIR = Join-Path $root 'target'
$env:CARGO_HOME = Join-Path $env:CARGO_TARGET_DIR 'local/cargo'
$env:TEMP = Join-Path $env:CARGO_TARGET_DIR 'local/tmp'
$env:TMP = $env:TEMP
New-Item -ItemType Directory -Force $env:TEMP, $env:CARGO_HOME | Out-Null

if ($env:EE_RUST_BIN) { $env:PATH = "$env:EE_RUST_BIN;$env:PATH" }
$version = & rustc -V
if ($LASTEXITCODE -ne 0 -or $version -notmatch '^rustc 1\.99\.1 ') {
    throw 'Install Rust 1.99.1 or point EE_RUST_BIN to that installed toolchain.'
}
if ((& rustc -vV) -match '^host: .*windows-msvc$' -and -not $env:VCToolsInstallDir) {
    $vswhere = Join-Path ${env:ProgramFiles(x86)} 'Microsoft Visual Studio/Installer/vswhere.exe'
    $install = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    if (-not $install) { throw 'Install Visual Studio C++ Build Tools and a Windows SDK.' }
    $env:VSCMD_SKIP_SENDTELEMETRY = '1'
    & (Join-Path $install 'Common7/Tools/Launch-VsDevShell.ps1') -Arch amd64 -HostArch amd64 -SkipAutomaticLocation | Out-Null
}
& cargo @args
exit $LASTEXITCODE
