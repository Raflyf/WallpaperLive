#Requires -Version 5.1
[CmdletBinding()]
param(
    [string]$PackageName = 'Raflyf.WallpaperLive',
    [string]$Publisher = 'CN=Raflyf',
    [string]$PublisherDisplayName = 'Raflyf',
    [string]$OutputDirectory,
    [string]$DecoderPath,
    [string]$AppExe
)

$ErrorActionPreference = 'Stop'

function Assert-NoReparsePoint {
    param([Parameter(Mandatory)][string]$Path)
    $current = [IO.Path]::GetFullPath($Path)
    while (-not [string]::IsNullOrEmpty($current)) {
        if (Test-Path -LiteralPath $current) {
            $attrs = [IO.File]::GetAttributes($current)
            if ($attrs -band [IO.FileAttributes]::ReparsePoint) {
                throw "Refusing reparse point in path: $current"
            }
        }
        $parent = [IO.Path]::GetDirectoryName($current)
        if ($parent -eq $current) { break }
        $current = $parent
    }
}

function Find-SdkTool {
    param([Parameter(Mandatory)][string]$Name)
    $roots = @()
    if (-not [string]::IsNullOrWhiteSpace($env:WindowsSdkVerBinPath)) {
        $roots += (Join-Path $env:WindowsSdkVerBinPath 'x64')
    }
    if (-not [string]::IsNullOrWhiteSpace($env:WindowsSdkDir)) {
        $binDir = Join-Path $env:WindowsSdkDir 'bin'
        if (Test-Path -LiteralPath $binDir -PathType Container) {
            $versions = Get-ChildItem -LiteralPath $binDir -Directory | Sort-Object Name -Descending
            foreach ($v in $versions) { $roots += (Join-Path $v.FullName 'x64') }
        }
    }
    if (-not [string]::IsNullOrWhiteSpace(${env:ProgramFiles(x86)})) {
        $binDir = Join-Path ${env:ProgramFiles(x86)} 'Windows Kits\10\bin'
        if (Test-Path -LiteralPath $binDir -PathType Container) {
            $versions = Get-ChildItem -LiteralPath $binDir -Directory | Sort-Object Name -Descending
            foreach ($v in $versions) { $roots += (Join-Path $v.FullName 'x64') }
        }
    }
    foreach ($dir in $roots) {
        $candidate = Join-Path $dir $Name
        if (Test-Path -LiteralPath $candidate -PathType Leaf) {
            return $candidate
        }
    }
    $cmd = Get-Command $Name -CommandType Application -ErrorAction SilentlyContinue
    if ($cmd) { return $cmd.Source }
    return $null
}

function Escape-XmlAttr {
    param([Parameter(Mandatory)][string]$Value)
    return [Security.SecurityElement]::Escape($Value)
}

$root = Split-Path -Parent $PSScriptRoot
if (-not $PSBoundParameters.ContainsKey('OutputDirectory')) { $OutputDirectory = Join-Path $root 'dist' }
$OutputDirectory = [IO.Path]::GetFullPath($OutputDirectory)
Assert-NoReparsePoint -Path $OutputDirectory

$cargo = Get-Content -LiteralPath (Join-Path $root 'Cargo.toml') -Raw
if ($cargo -notmatch '(?m)^version\s*=\s*"(\d+\.\d+\.\d+)"') {
    throw 'Package version in Cargo.toml must be numeric X.Y.Z.'
}
$version = $Matches[1]
$msixVersion = "$version.0"

$updateRs = Get-Content -LiteralPath (Join-Path $root 'src\update.rs') -Raw
if ($updateRs -notmatch 'DECODER_DLL_SHA256:\s*&str\s*=\s*"([0-9a-fA-F]{64})"') {
    throw 'Could not read pinned DECODER_DLL_SHA256 from src/update.rs.'
}
$expectedDecoderSha = $Matches[1].ToLowerInvariant()

if (-not $PSBoundParameters.ContainsKey('DecoderPath')) {
    $DecoderPath = Join-Path $root 'runtime\libmpv-2.dll'
}
$DecoderPath = [IO.Path]::GetFullPath($DecoderPath)
if (-not (Test-Path -LiteralPath $DecoderPath -PathType Leaf)) {
    throw "Bundled decoder missing at $DecoderPath. Run scripts/Get-Decoder.ps1 first."
}
Assert-NoReparsePoint -Path $DecoderPath
$actualDecoderSha = (Get-FileHash -LiteralPath $DecoderPath -Algorithm SHA256).Hash.ToLowerInvariant()
if ($actualDecoderSha -ne $expectedDecoderSha) {
    throw "Decoder SHA-256 mismatch: expected $expectedDecoderSha, got $actualDecoderSha."
}

$makeappx = Find-SdkTool -Name 'makeappx.exe'
if (-not $makeappx) {
    throw 'Windows SDK makeappx.exe not found. Install the Windows 10/11 SDK.'
}
$makepri = Find-SdkTool -Name 'makepri.exe'

$msixAssets = Join-Path $root 'assets\msix'
if (-not (Test-Path -LiteralPath (Join-Path $msixAssets 'StoreLogo.png') -PathType Leaf)) {
    throw "MSIX visual assets missing under $msixAssets."
}

$prevEncodedFlags = $env:CARGO_ENCODED_RUSTFLAGS
Push-Location -LiteralPath $root
try {
    if (-not $PSBoundParameters.ContainsKey('AppExe')) {
        $cargoHome = if ([string]::IsNullOrWhiteSpace($env:CARGO_HOME)) {
            Join-Path $env:USERPROFILE '.cargo'
        } else {
            $env:CARGO_HOME
        }
        $flags = @(
            '-C', 'control-flow-guard=checks',
            "--remap-path-prefix=$cargoHome=/cargo",
            "--remap-path-prefix=$env:USERPROFILE=/user",
            "--remap-path-prefix=$root=/src"
        )
        $env:CARGO_ENCODED_RUSTFLAGS = $flags -join [char]0x1f
        & cargo build --locked --release --features store --bin wallpaperlive
        if ($LASTEXITCODE -ne 0) { throw "cargo build --features store failed (exit $LASTEXITCODE)." }

        $targetDir = Join-Path $root 'target'
        try {
            $meta = (& cargo metadata --format-version 1 --no-deps | ConvertFrom-Json)
            if ($LASTEXITCODE -eq 0 -and -not [string]::IsNullOrWhiteSpace($meta.target_directory)) {
                $targetDir = $meta.target_directory
            }
        } catch {}
        $AppExe = Join-Path $targetDir 'release\wallpaperlive.exe'
    } else {
        $AppExe = (Resolve-Path -LiteralPath $AppExe).ProviderPath
    }
} finally {
    $env:CARGO_ENCODED_RUSTFLAGS = $prevEncodedFlags
    Pop-Location
}

if (-not (Test-Path -LiteralPath $AppExe -PathType Leaf)) {
    throw "Store build executable not found at $AppExe."
}
Assert-NoReparsePoint -Path $AppExe

[IO.Directory]::CreateDirectory($OutputDirectory) | Out-Null
$output = Join-Path $OutputDirectory "WallpaperLive-v$version-x64.msix"
$stageBase = Join-Path ([IO.Path]::GetTempPath()) ("wl-msix-" + [Guid]::NewGuid().ToString('N'))
$stage = Join-Path $stageBase 'pkg'
[IO.Directory]::CreateDirectory($stage) | Out-Null
[IO.Directory]::CreateDirectory((Join-Path $stage 'runtime')) | Out-Null
[IO.Directory]::CreateDirectory((Join-Path $stage 'Assets')) | Out-Null

try {
    [IO.File]::Copy($AppExe, (Join-Path $stage 'wallpaperlive.exe'), $true)
    [IO.File]::Copy($DecoderPath, (Join-Path $stage 'runtime\libmpv-2.dll'), $true)
    [IO.File]::Copy((Join-Path $root 'LICENSE'), (Join-Path $stage 'LICENSE'), $true)
    [IO.File]::Copy((Join-Path $root 'THIRD_PARTY.md'), (Join-Path $stage 'THIRD_PARTY.md'), $true)
    [IO.File]::Copy((Join-Path $root 'README.md'), (Join-Path $stage 'README.md'), $true)
    foreach ($png in Get-ChildItem -LiteralPath $msixAssets -Filter '*.png' -File) {
        [IO.File]::Copy($png.FullName, (Join-Path $stage ("Assets\" + $png.Name)), $true)
    }

    $template = Get-Content -LiteralPath (Join-Path $root 'installer\AppxManifest.template.xml') -Raw
    $manifest = $template.
        Replace('__PACKAGE_NAME__', (Escape-XmlAttr $PackageName)).
        Replace('__PUBLISHER__', (Escape-XmlAttr $Publisher)).
        Replace('__PUBLISHER_DISPLAY_NAME__', (Escape-XmlAttr $PublisherDisplayName)).
        Replace('__VERSION__', (Escape-XmlAttr $msixVersion))
    [IO.File]::WriteAllText((Join-Path $stage 'AppxManifest.xml'), $manifest, (New-Object Text.UTF8Encoding($false)))

    if ($makepri) {
        $priCfg = Join-Path $stageBase 'priconfig.xml'
        & $makepri createconfig /cf $priCfg /dq en-US /o | Out-Null
        if ($LASTEXITCODE -ne 0) { throw "makepri createconfig failed (exit $LASTEXITCODE)." }
        & $makepri new /pr $stage /cf $priCfg /mn (Join-Path $stage 'AppxManifest.xml') /of (Join-Path $stage 'resources.pri') /o | Out-Null
        if ($LASTEXITCODE -ne 0) { throw "makepri new failed (exit $LASTEXITCODE)." }
    }

    & $makeappx pack /o /v /d $stage /p $output
    if ($LASTEXITCODE -ne 0) { throw "makeappx pack failed (exit $LASTEXITCODE)." }
} finally {
    if (Test-Path -LiteralPath $stageBase -PathType Container) {
        [IO.Directory]::Delete($stageBase, $true)
    }
}

$artifact = Get-Item -LiteralPath $output
Write-Output "MSIX Package: $output"
Write-Output "Identity: $PackageName | Publisher: $Publisher | Version: $msixVersion"
Write-Output "Bytes: $($artifact.Length)"
Write-Output "SHA256: $((Get-FileHash -LiteralPath $output -Algorithm SHA256).Hash)"
if ($PackageName -eq 'Raflyf.WallpaperLive' -or $Publisher -eq 'CN=Raflyf') {
    Write-Output 'NOTE: Local test identity used. Before uploading to Microsoft Store, re-run with -PackageName, -Publisher, and -PublisherDisplayName from Partner Center -> Product Identity.'
}
