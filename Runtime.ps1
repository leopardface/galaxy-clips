$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Net.ServicePointManager]::SecurityProtocol = [Net.SecurityProtocolType]::Tls12
$base = $PSScriptRoot
$stage = Join-Path $base ('stage-' + [guid]::NewGuid().ToString('N'))
$runtime = Join-Path $base 'Runtime'
function Get-Component($uri,$hash,$name) {
    Write-Output "Downloading $name ..."
    $archive = Join-Path $stage "$name.zip"
    $curl = Join-Path $env:SystemRoot 'System32\curl.exe'
    if (Test-Path -LiteralPath $curl) {
        & $curl -q -fLsS --retry 3 --connect-timeout 30 --output $archive $uri
        if ($LASTEXITCODE -ne 0) { throw "Unable to download $name. Check your connection and retry." }
    } else { Invoke-WebRequest -UseBasicParsing -Uri $uri -OutFile $archive }
    if ((Get-FileHash -LiteralPath $archive -Algorithm SHA256).Hash -ne $hash) { throw "Checksum mismatch for $name" }
    Write-Output "Verified $name. Extracting ..."
    [IO.Compression.ZipFile]::ExtractToDirectory($archive,(Join-Path $stage $name))
}
try {
    if (!( [Environment]::Is64BitOperatingSystem )) { throw "Windows x64 is required" }
    for ($n=0; $n -lt 60 -and (Get-Process -Name GalaxyClipsRust -ErrorAction SilentlyContinue); $n++) { Start-Sleep -Milliseconds 250 }
    if (Get-Process -Name GalaxyClipsRust -ErrorAction SilentlyContinue) { throw 'Exit Galaxy Clips Rust from the tray first.' }
    $bin = Join-Path $runtime 'bin\64bit'
    $marker = Join-Path $runtime 'engine-version.txt'
    $engineVersion = 'obs-rust-1.0.0-ffmpeg-9.1'
    if ((Test-Path -LiteralPath $marker) -and ((Get-Content -LiteralPath $marker -Raw).Trim() -eq $engineVersion)) {
        $missing = @('ffmpeg.exe','ffprobe.exe','ffplay.exe','obs.dll','obs-ffmpeg-mux.exe','GalaxyClipsRust.exe') | Where-Object { !(Test-Path -LiteralPath (Join-Path $bin $_)) }
        if (!$missing) {
            $dest = Join-Path $bin 'GalaxyClipsRust.exe'
            Copy-Item -LiteralPath (Join-Path $base 'GalaxyClipsRust.exe') -Destination "$dest.new" -Force
            Copy-Item -LiteralPath (Join-Path $base 'Assets') -Destination $bin -Recurse -Force
            [IO.File]::Replace("$dest.new",$dest,"$dest.previous")
            Write-Output 'Application updated. Reused verified runtime.'
            exit 0
        }
    }
    Add-Type -AssemblyName System.IO.Compression.FileSystem
    New-Item -ItemType Directory -Path $stage | Out-Null
    Get-Component 'https://github.com/obs-rust/obs-studio/releases/download/obs-studio-rust-v1.0.0/OBS-Studio-Rust-1.0.0-windows-x64.zip' 'e07b77781519ae1c9cdcadb7444c13d26cc8fd04d4a3c18531808b24d52534c2' 'RustOBS'
    Get-Component 'https://www.gyan.dev/ffmpeg/builds/packages/ffmpeg-9.1-essentials_build.zip' 'b9bbbb3acece000cbeec994f856649354e52c773807841e78908374b24d658fd' 'FFmpeg'
    $obs = Join-Path $stage 'RustOBS'
    $bin = Join-Path $obs 'bin\64bit'
    foreach ($relative in @('bin\64bit\obs.dll','bin\64bit\obs-ffmpeg-mux.exe','core\win-capture\win-capture.dll','core\win-wasapi\win-wasapi.dll','core\obs-ffmpeg\obs-ffmpeg.dll','core\obs-x264\obs-x264.dll','data\libobs\default.effect')) {
        if (!(Test-Path -LiteralPath (Join-Path $obs $relative))) { throw "Missing $relative" }
    }
    foreach ($tool in @('ffmpeg','ffplay','ffprobe')) {
        Copy-Item -LiteralPath (Join-Path $stage "FFmpeg\ffmpeg-9.1-essentials_build\bin\$tool.exe") -Destination $bin
    }
    Copy-Item -LiteralPath (Join-Path $stage 'FFmpeg\ffmpeg-9.1-essentials_build\LICENSE') -Destination (Join-Path $bin 'FFMPEG-LICENSE.txt')
    Copy-Item -LiteralPath (Join-Path $base 'GalaxyClipsRust.exe') -Destination $bin
    Copy-Item -LiteralPath (Join-Path $base 'Assets') -Destination $bin -Recurse
    Set-Content -LiteralPath (Join-Path $obs 'engine-version.txt') -Value $engineVersion
    if (Test-Path -LiteralPath $runtime) {
        if (!(Test-Path -LiteralPath (Join-Path $runtime 'bin\64bit\GalaxyClipsRust.exe'))) {throw 'Unknown Runtime directory. Move it before installing.'}
        Move-Item -LiteralPath $runtime -Destination (Join-Path $stage 'old')
    }
    try { Move-Item -LiteralPath $obs -Destination $runtime }
    catch { if (Test-Path -LiteralPath (Join-Path $stage 'old')) {Move-Item -LiteralPath (Join-Path $stage 'old') -Destination $runtime}; throw }
    Write-Output 'Galaxy Clips Rust installed.'
} catch {
    Write-Output $_.Exception.Message
    $_.Exception.Message | Set-Content -LiteralPath (Join-Path $base 'setup-error.txt')
    exit 1
} finally { if (Test-Path -LiteralPath $stage) { Remove-Item -LiteralPath $stage -Recurse -Force -ErrorAction SilentlyContinue } }
