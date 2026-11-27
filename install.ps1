# Usage: [Net.ServicePointManager]::SecurityProtocol = 'Tls12'; irm https://boat.dev/estimate.ps1 | iex
# Flags: & ([scriptblock]::Create((irm https://boat.dev/estimate.ps1))) --by-project
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
# Windows PowerShell 5.1 may default to TLS 1.0, which GitHub refuses.
[Net.ServicePointManager]::SecurityProtocol = [Net.ServicePointManager]::SecurityProtocol -bor [Net.SecurityProtocolType]::Tls12

$repo = if ($env:BOAT_ESTIMATE_REPO) { $env:BOAT_ESTIMATE_REPO } else { 'Hexay/boat-estimate' }
$tag = if ($env:BOAT_ESTIMATE_TAG) { $env:BOAT_ESTIMATE_TAG } else { 'latest' }
# x64 PowerShell on ARM64 reports AMD64; the x64 build runs there under emulation.
$arch = if ($env:PROCESSOR_ARCHITECTURE -eq 'ARM64') { 'aarch64' } else { 'x86_64' }
$asset = "boat-estimate-$arch-pc-windows-msvc.zip"
$url = if ($tag -eq 'latest') {
    "https://github.com/$repo/releases/latest/download/$asset"
} else {
    "https://github.com/$repo/releases/download/$tag/$asset"
}

$tmp = Join-Path ([IO.Path]::GetTempPath()) ("boat-estimate-" + [guid]::NewGuid())
New-Item -ItemType Directory -Path $tmp | Out-Null
try {
    Invoke-WebRequest -Uri $url -OutFile (Join-Path $tmp $asset) -UseBasicParsing
    Expand-Archive -Path (Join-Path $tmp $asset) -DestinationPath $tmp
    & (Join-Path $tmp 'boat-estimate.exe') @args
} finally {
    Remove-Item -Recurse -Force $tmp -ErrorAction SilentlyContinue
}
