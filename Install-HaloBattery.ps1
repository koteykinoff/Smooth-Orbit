param(
    [string]$BundleRoot=(Join-Path $PSScriptRoot 'third-party\HaloBattery'),
    [string]$ProgramsRoot=(Join-Path $env:LOCALAPPDATA 'Programs'),
    [string]$ProfileRoot=(Join-Path $env:APPDATA 'HaloBattery'),
    [string]$OrbitProfile=(Join-Path $env:LOCALAPPDATA 'SmoothOrbit'),
    [switch]$NoShortcut
)
$ErrorActionPreference='Stop'
$utf=New-Object Text.UTF8Encoding($false)
$managed=Join-Path $ProgramsRoot 'OrbitHaloBattery'
$existing=Join-Path $ProgramsRoot 'HaloBattery\HaloBattery.exe'
$exe=Join-Path $managed 'HaloBattery.exe'
if(Test-Path -LiteralPath $existing){$exe=$existing}
elseif(!(Test-Path -LiteralPath $exe)){
    $zip=Join-Path $BundleRoot 'HaloBattery-2.1.1.zip'
    $sha=[Security.Cryptography.SHA256]::Create()
    try{$hash=[BitConverter]::ToString($sha.ComputeHash([IO.File]::ReadAllBytes($zip))).Replace('-','').ToLowerInvariant()}finally{$sha.Dispose()}
    if($hash -ne '4c84326d32615a72b488d549fefa67e822f54ccfce40888bf0f6c3d483d4c064'){throw 'Halo Battery archive checksum mismatch.'}
    if(Test-Path -LiteralPath $managed){throw 'Halo Battery destination already exists without its executable.'}
    [void][IO.Directory]::CreateDirectory($ProgramsRoot)
    $stage=Join-Path $ProgramsRoot ('Orbit-Halo-stage-'+[guid]::NewGuid().ToString('N'))
    try{
        Add-Type -AssemblyName System.IO.Compression.FileSystem
        [IO.Compression.ZipFile]::ExtractToDirectory($zip,$stage)
        $unpacked=Join-Path $stage 'HaloBattery'
        $candidate=Join-Path $unpacked 'HaloBattery.exe'
        if(!(Test-Path -LiteralPath $candidate)){throw 'Halo Battery executable is missing from the archive.'}
        # Preserve the upstream licenses and provide the matching source offline.
        $legal=Join-Path $unpacked 'Orbit-distribution'
        [void][IO.Directory]::CreateDirectory($legal)
        Copy-Item -LiteralPath (Join-Path $BundleRoot 'HaloBattery-2.1.1-source.zip') -Destination $legal
        Copy-Item -LiteralPath (Join-Path $BundleRoot 'NOTICE.md') -Destination $legal
        foreach($name in 'LICENSE','THIRD_PARTY_LICENSES.md'){
            Copy-Item -LiteralPath (Join-Path $BundleRoot $name) -Destination $legal
        }
        Move-Item -LiteralPath $unpacked -Destination $managed
    }finally{
        $resolved=[IO.Path]::GetFullPath($stage)
        $parent=[IO.Path]::GetFullPath($ProgramsRoot).TrimEnd('\')+'\'
        if($resolved.StartsWith($parent,[StringComparison]::OrdinalIgnoreCase) -and (Split-Path $resolved -Leaf).StartsWith('Orbit-Halo-stage-')){
            if(Test-Path -LiteralPath $resolved){Remove-Item -LiteralPath $resolved -Recurse -Force}
        }
    }
}
# Only seed a new profile. Never rewrite an existing or running Halo's settings.
[void][IO.Directory]::CreateDirectory($ProfileRoot)
$config=Join-Path $ProfileRoot 'config.json'
if(!(Test-Path -LiteralPath $config) -and !(Get-Process HaloBattery -ErrorAction SilentlyContinue | Where-Object {$_.Path -eq $exe})){
    [IO.File]::WriteAllText($config,'{"display_mode":"tray","status_file":true}',$utf)
}
[void][IO.Directory]::CreateDirectory($OrbitProfile)
[IO.File]::WriteAllText((Join-Path $OrbitProfile 'halo-path.txt'),$exe,$utf)
if(!$NoShortcut){
    $link=(New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path ([Environment]::GetFolderPath('Programs')) 'Halo Battery.lnk'))
    $link.TargetPath=$exe;$link.WorkingDirectory=Split-Path $exe;$link.Save()
}
Write-Output ('Halo Battery ready: '+$exe)
