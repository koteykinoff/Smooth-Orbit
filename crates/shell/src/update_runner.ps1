param(
 [Parameter(Mandatory=$true)][string]$Installer,
 [Parameter(Mandatory=$true)][string]$StatusFile,
 [Parameter(Mandatory=$true)][string]$LogFile,
 [Parameter(Mandatory=$true)][string]$Tag,
 [Parameter(Mandatory=$true)][string]$TargetExecutable,
 [Parameter(Mandatory=$true)][string]$ExpectedHash,
 [ValidateRange(1,3600)][int]$TimeoutSeconds=180
)
$ErrorActionPreference='Stop'
$utf=New-Object Text.UTF8Encoding($false)
function Set-UpdateStatus([string]$phase,[string]$message){
 $data=@{phase=$phase;tag=$Tag;message=$message;updated_unix=[DateTimeOffset]::UtcNow.ToUnixTimeSeconds();pid=$PID}
 $tmp=$StatusFile+'.'+$PID+'.tmp'
 [IO.File]::WriteAllText($tmp,($data|ConvertTo-Json -Compress),$utf)
 Move-Item -LiteralPath $tmp -Destination $StatusFile -Force
}
try{
 [void][IO.Directory]::CreateDirectory((Split-Path $StatusFile))
 Set-UpdateStatus 'installing' 'Installer started'
 $arguments=@('-NoProfile','-ExecutionPolicy','Bypass','-File',('"'+$Installer+'"'),'-Update')
 $process=Start-Process powershell.exe -ArgumentList $arguments -WindowStyle Hidden -PassThru -RedirectStandardOutput $LogFile -RedirectStandardError ($LogFile+'.errors')
 $null=$process.Handle
 if(!$process.WaitForExit($TimeoutSeconds*1000)){
  Stop-Process -Id $process.Id -ErrorAction SilentlyContinue
  throw 'Installer timed out. See update.log and update.log.errors.'
 }
 foreach($path in $LogFile,($LogFile+'.errors')){
  if(Test-Path -LiteralPath $path){try{$content=[IO.File]::ReadAllText($path);[IO.File]::WriteAllText($path,$content,$utf)}catch{}}
 }
 if($process.ExitCode -ne 0){throw ('Installer exited with code '+$process.ExitCode+'. See update.log.errors.')}
 if(!(Test-Path -LiteralPath $TargetExecutable)){throw 'Installer finished without the application executable.'}
 $sha=[Security.Cryptography.SHA256]::Create()
 try{$actual=[BitConverter]::ToString($sha.ComputeHash([IO.File]::ReadAllBytes($TargetExecutable))).Replace('-','')}finally{$sha.Dispose()}
 if($actual -ine $ExpectedHash){throw 'Installer finished but the installed executable was not updated.'}
 Set-UpdateStatus 'complete' 'Update installed'
 exit 0
}catch{
 try{[IO.File]::AppendAllText($LogFile+'.errors',[Environment]::NewLine+$_.Exception.Message,$utf)}catch{}
 Set-UpdateStatus 'error' $_.Exception.Message
 exit 1
}
