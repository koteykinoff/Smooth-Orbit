param([switch]$Start,[switch]$RegisterStartup)
$ErrorActionPreference='Stop'
$installDir=Join-Path $env:LOCALAPPDATA 'Programs\CoreTemp'
$exe=Join-Path $installDir 'Core Temp.exe'
$expected='407a5dffbcaf43098200b7f6ae7875974cb7f1891b535837055de09a1f3d154f'
$utf=New-Object Text.UTF8Encoding($false)
if(!(Test-Path -LiteralPath $exe)){
 $tempRoot=[IO.Path]::GetFullPath([IO.Path]::GetTempPath())
 $stage=Join-Path $tempRoot ('Orbit-CoreTemp-'+[guid]::NewGuid().ToString('N'))
 [void][IO.Directory]::CreateDirectory($stage)
 try{
  $zip=Join-Path $stage 'CoreTemp64.zip'
  [Net.ServicePointManager]::SecurityProtocol=[Net.SecurityProtocolType]::Tls12
  $downloaded=$false
  foreach($url in 'https://alcpu.com/CoreTemp/CoreTemp64.zip','https://www.alcpu.com/CoreTemp/CoreTemp64.zip'){
   try{Invoke-WebRequest -UseBasicParsing -Uri $url -OutFile $zip -TimeoutSec 30;$downloaded=$true;break}catch{$lastError=$_.Exception.Message}
  }
  if(!$downloaded){throw ('Core Temp download failed: '+$lastError)}
  $sha=[Security.Cryptography.SHA256]::Create()
  try{$actual=[BitConverter]::ToString($sha.ComputeHash([IO.File]::ReadAllBytes($zip))).Replace('-','')}finally{$sha.Dispose()}
  if($actual -ine $expected){throw 'Core Temp archive changed. Update the published checksum before installing.'}
  Add-Type -AssemblyName System.IO.Compression.FileSystem
  $unpacked=Join-Path $stage 'unpacked'
  [IO.Compression.ZipFile]::ExtractToDirectory($zip,$unpacked)
  $candidate=Join-Path $unpacked 'Core Temp.exe'
  if(!(Get-Command Get-AuthenticodeSignature -ErrorAction SilentlyContinue)){Import-Module "$env:WINDIR\System32\WindowsPowerShell\v1.0\Modules\Microsoft.PowerShell.Security" -ErrorAction Stop}
  $signature=Get-AuthenticodeSignature -FilePath $candidate
  if($signature.Status -ne 'Valid' -or $signature.SignerCertificate.Subject -notmatch '(^|,\s*)O=ALCPU(,|$)'){throw 'Core Temp publisher signature could not be verified.'}
  [void][IO.Directory]::CreateDirectory($installDir)
  Copy-Item -Path (Join-Path $unpacked '*') -Destination $installDir -Recurse -Force
 }finally{
  $full=[IO.Path]::GetFullPath($stage)
  if($full.StartsWith($tempRoot,[StringComparison]::OrdinalIgnoreCase) -and (Split-Path $full -Leaf).StartsWith('Orbit-CoreTemp-')){
   Remove-Item -LiteralPath $full -Recurse -Force -ErrorAction SilentlyContinue
  }
 }
}
$ini=Join-Path $installDir 'Core Temp.ini'
if(!(Test-Path -LiteralPath $ini)){
 [IO.File]::WriteAllText($ini,"[Display]`r`nMinimized=1;`r`nCloseToSystray=1;`r`nHideTaskbarButton=1;`r`n[Advanced]`r`nSnmpSharedMemory=1;`r`n",$utf)
}
$shortcut=(New-Object -ComObject WScript.Shell).CreateShortcut((Join-Path ([Environment]::GetFolderPath('Programs')) 'Core Temp (CPU temperature).lnk'))
$shortcut.TargetPath=$exe;$shortcut.WorkingDirectory=$installDir;$shortcut.WindowStyle=7;$shortcut.Save()
if($RegisterStartup){
 $admin=New-Object Security.Principal.WindowsPrincipal([Security.Principal.WindowsIdentity]::GetCurrent())
 if(!$admin.IsInRole([Security.Principal.WindowsBuiltInRole]::Administrator)){throw 'Core Temp hardware access and startup setup require administrator approval.'}
 $user=[Security.Principal.WindowsIdentity]::GetCurrent().Name
 $action=New-ScheduledTaskAction -Execute $exe -WorkingDirectory $installDir
 $trigger=New-ScheduledTaskTrigger -AtLogOn -User $user
 $principal=New-ScheduledTaskPrincipal -UserId $user -LogonType Interactive -RunLevel Highest
 $settings=New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero) -MultipleInstances IgnoreNew
 Register-ScheduledTask -TaskName 'SmoothOrbit-CoreTemp' -Action $action -Trigger $trigger -Settings $settings -Principal $principal -Force | Out-Null
}
if($Start -and !(Get-Process 'Core Temp' -ErrorAction SilentlyContinue)){
 Start-Process -FilePath $exe -WorkingDirectory $installDir -WindowStyle Minimized | Out-Null
}
Write-Output ('Core Temp installed: '+$exe)
