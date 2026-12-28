param([string]$Destination=(Join-Path $PSScriptRoot 'third-party\HaloBattery'))
$ErrorActionPreference='Stop'
function Get-BundleHash($path){
    $sha=[Security.Cryptography.SHA256]::Create()
    $stream=[IO.File]::OpenRead($path)
    try{return [BitConverter]::ToString($sha.ComputeHash($stream)).Replace('-','').ToLowerInvariant()}
    finally{$stream.Dispose();$sha.Dispose()}
}
[void][IO.Directory]::CreateDirectory($Destination)
[Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12
$binary=Join-Path $Destination 'HaloBattery-2.1.1.zip'
$source=Join-Path $Destination 'HaloBattery-2.1.1-source.zip'
if(!(Test-Path -LiteralPath $binary)){
    Invoke-WebRequest -UseBasicParsing 'https://github.com/HeyOkay/HaloBattery/releases/download/v2.1.1/HaloBattery-2.1.1.zip' -OutFile $binary -TimeoutSec 120
}
if((Get-BundleHash $binary) -ne '4c84326d32615a72b488d549fefa67e822f54ccfce40888bf0f6c3d483d4c064'){throw 'Halo Battery archive checksum mismatch.'}
if(!(Test-Path -LiteralPath $source)){
    Invoke-WebRequest -UseBasicParsing 'https://codeload.github.com/HeyOkay/HaloBattery/zip/ee15d11bf5a360d84db7ef44b9a38930b18ec0fb' -OutFile $source -TimeoutSec 120
}
if((Get-BundleHash $source) -ne '39df6096f7c6869ac4386d3b39c1c46ee6a9fdbd3c93f6d52865471998e07c04'){throw 'Halo Battery source checksum mismatch.'}
Add-Type -AssemblyName System.IO.Compression.FileSystem
$zip=[IO.Compression.ZipFile]::OpenRead($source)
try{
    $prefix='HaloBattery-ee15d11bf5a360d84db7ef44b9a38930b18ec0fb/'
    foreach($name in 'LICENSE','LICENSE-EXCEPTION.txt','THIRD_PARTY_LICENSES.md','Directory.Build.props','README.md'){
        if(!$zip.GetEntry($prefix+$name)){throw ('Incomplete Halo Battery source archive: '+$name)}
    }
    foreach($name in 'LICENSE','THIRD_PARTY_LICENSES.md'){
        [IO.Compression.ZipFileExtensions]::ExtractToFile($zip.GetEntry($prefix+$name),(Join-Path $Destination $name),$true)
    }
}finally{$zip.Dispose()}
Write-Output 'Verified Halo Battery 2.1.1 binary and matching source bundle.'
