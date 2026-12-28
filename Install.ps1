param([switch]$Update,[switch]$VerifyOnly,[switch]$Preview,[string]$TestFolder)
$ErrorActionPreference='Stop'
$SkipTemperature=$env:ORBIT_SKIP_TEMPERATURE -eq '1'
$withHalo=$env:ORBIT_SKIP_HALO -ne '1'
Set-Location -LiteralPath $PSScriptRoot
$enhanced=Test-Path -LiteralPath '.\Syncthing.md'
$installDir=Join-Path $env:LOCALAPPDATA 'Programs\SmoothOrbit'
$profileDir=Join-Path $env:LOCALAPPDATA 'SmoothOrbit'
$edition=if($enhanced){'Enhanced'}else{'Standard'}
$utf=New-Object System.Text.UTF8Encoding($false)
function Get-OrbitHash($name){
    $algo=[Security.Cryptography.SHA256]::Create()
    $stream=[IO.File]::OpenRead($ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($name))
    try {return [BitConverter]::ToString($algo.ComputeHash($stream)).Replace('-','').ToLowerInvariant()}
    finally {$stream.Dispose();$algo.Dispose()}
}
function Test-OrbitPackage {
    if(!(Test-Path -LiteralPath '.\SHA256SUMS')){throw 'This is a source archive. Download Smooth-Orbit-Enhanced.zip from Releases and extract the entire archive before running Install.cmd.'}
    $seen=@{}
    foreach($line in Get-Content -LiteralPath '.\SHA256SUMS'){
        if($line -notmatch '^([a-f0-9]{64})  ([a-z0-9._/-]+)$'){throw 'Invalid manifest'}
        $expected=$Matches[1];$file=$Matches[2]
        if($file.Contains('..') -or $file.StartsWith('/') -or $seen[$file]){throw 'Invalid file name'}
        $seen[$file]=$true
        if((Get-OrbitHash $file) -ne $expected){throw "Checksum mismatch ($file)"}
    }
    foreach($f in Get-ChildItem -File -Recurse){
        $rel=$f.FullName.Substring($PSScriptRoot.Length+1).Replace('\','/')
        if($rel -ne 'SHA256SUMS' -and !$seen[$rel]){throw "Unknown file ($rel). Extract into a clean folder."}
    }
    foreach($need in 'bin/smooth.exe','bin/Silky/send.exe','config.toml','Install.ps1','modules/servers.py','Install-HaloBattery.ps1','third-party/HaloBattery/HaloBattery-2.1.1.zip','third-party/HaloBattery/HaloBattery-2.1.1-source.zip','third-party/HaloBattery/LICENSE','third-party/HaloBattery/THIRD_PARTY_LICENSES.md','third-party/HaloBattery/NOTICE.md'){
        if(!$seen[$need]){throw "Missing $need"}
    }
}
Test-OrbitPackage
if($VerifyOnly){Write-Output "Verified Smooth Orbit $edition";exit 0}
if($TestFolder){
    if(Test-Path -LiteralPath $TestFolder){throw 'Use a new empty test location'}
    $installDir=Join-Path $TestFolder 'program'
    $profileDir=Join-Path $TestFolder 'profile'
}
$live=Join-Path $installDir 'smooth.exe'
$config=Join-Path $profileDir 'config.toml'
$vpnFile=Join-Path $installDir 'servers.py'
$syncFile=Join-Path $installDir 'Syncthing.md'
$withVpn=Test-Path $vpnFile
$withSync=$enhanced -and ((Test-Path $syncFile) -or !(Test-Path $live))
$atLogin=$false
$startIncy=$false
$incyPath=Join-Path $env:LOCALAPPDATA 'Programs\INCY\incy.exe'
$vpnPath=Join-Path $profileDir 'incy-path.txt'
if(Test-Path $vpnPath){$incyPath=[IO.File]::ReadAllText($vpnPath).Trim()}
if(!$Update -and !$TestFolder){
    Add-Type -AssemblyName System.Windows.Forms,System.Drawing
    [Windows.Forms.Application]::EnableVisualStyles()
    $form=New-Object Windows.Forms.Form
    $form.Text="Smooth Orbit   /   $edition"
    $form.StartPosition='CenterScreen';$form.FormBorderStyle='FixedDialog';$form.MaximizeBox=$false
    $form.ClientSize=New-Object Drawing.Size(570,590)
    $form.BackColor=[Drawing.Color]::FromArgb(24,27,34)
    $form.ForeColor=[Drawing.Color]::White
    $form.Font=New-Object Drawing.Font('Segoe UI',10)
    $form.AutoScaleMode='Dpi'
    function Add-Control($type,$text,$x,$y,$w,$h){
        $ctrl=New-Object "Windows.Forms.$type"
        $ctrl.Text=$text;$ctrl.SetBounds($x,$y,$w,$h)
        $form.Controls.Add($ctrl)
        return $ctrl
    }
    $title=Add-Control Label 'Smooth Orbit' 28 20 326 46
    $title.Font=New-Object Drawing.Font('Segoe UI Semibold',22)
    $badge=Add-Control Label "1.0.2   /   $edition" 366 35 180 28
    $badge.ForeColor=[Drawing.Color]::SkyBlue
    $null=Add-Control Label 'Выбери модули для этого компьютера' 32 78 500 25
    $start=Add-Control CheckBox 'Запускать панель при входе в Windows' 32 118 492 30
    $start.Checked=[bool](Get-ItemProperty 'HKCU:\Software\Microsoft\Windows\CurrentVersion\Run' -ErrorAction SilentlyContinue).'Smooth Orbit'
    $vpn=Add-Control CheckBox 'Управлять установленным Incy VPN' 32 162 498 29
    $vpn.Checked=$withVpn
    $tray=Add-Control CheckBox 'Запускать Incy в трее при входе в Windows' 54 196 470 28
    $tray.Enabled=$vpn.Checked
    $tray.Checked=Test-Path (Join-Path ([Environment]::GetFolderPath('Startup')) 'Orbit Incy.lnk')
    $vpn.Add_CheckedChanged({$tray.Enabled=$vpn.Checked})
    $info=Add-Control Label 'Профили добавляются в Incy. Для выбора серверов нужен Python 3.' 54 230 478 45
    $info.ForeColor=[Drawing.Color]::LightGray
    $sync=Add-Control CheckBox 'Синхронизация заметок через Syncthing' 32 282 500 30
    $sync.Enabled=$enhanced;$sync.Checked=$withSync
    $mode=Add-Control ComboBox '' 54 320 450 32
    $mode.DropDownStyle='DropDownList'
    [void]$mode.Items.AddRange(@('Локальная сеть · два устройства','Свой сервер · VPS или VDS'))
    $mode.SelectedIndex=0;$mode.Enabled=$sync.Checked
    $sync.Add_CheckedChanged({$mode.Enabled=$sync.Checked})
    $desc=if($enhanced){'После установки откроется инструкция по подключению. Доступ получают только устройства, которые ты сам добавишь.'}else{'В Standard нет модуля синхронизации. Он доступен в Enhanced.'}
    $label=Add-Control Label $desc 54 360 470 60
    $label.ForeColor=[Drawing.Color]::LightGray
    $halo=Add-Control CheckBox 'Halo Battery из комплекта · заряд беспроводных устройств' 32 422 505 30
    $halo.Checked=$withHalo
    $null=Add-Control Label 'Панель временно скрывает штатную панель задач. Выход через ПКМ.' 32 460 505 42
    $cancel=Add-Control Button 'Отмена' 32 526 120 40
    $cancel.FlatStyle='Flat';$cancel.DialogResult='Cancel'
    $ok=Add-Control Button 'Установить и запустить' 274 526 264 40
    $ok.FlatStyle='Flat';$ok.BackColor=[Drawing.Color]::FromArgb(190,219,255);$ok.ForeColor=[Drawing.Color]::Black
    $ok.DialogResult='OK';$form.AcceptButton=$ok;$form.CancelButton=$cancel
    if($Preview){
        $form.ShowInTaskbar=$false
        $form.StartPosition='Manual'
        $form.Location=New-Object Drawing.Point(-10000,-10000)
        $form.Show()
        [Windows.Forms.Application]::DoEvents()
        $form.PerformLayout()
        $img=New-Object Drawing.Bitmap($form.Width,$form.Height)
        $form.DrawToBitmap($img,(New-Object Drawing.Rectangle(0,0,$form.Width,$form.Height)))
        $img.Save((Join-Path $env:TEMP 'orbit-setup-preview.png'))
        exit 0
    }
    if($form.ShowDialog() -ne 'OK'){exit 0}
    $atLogin=$start.Checked;$withVpn=$vpn.Checked;$withSync=$sync.Checked
    $withHalo=$halo.Checked
    $startIncy=$withVpn -and $tray.Checked
    if($withVpn -and !(Test-Path -LiteralPath $incyPath)){
        $dialog=New-Object Windows.Forms.OpenFileDialog
        $dialog.Title='Выбери установленный Incy';$dialog.Filter='Incy|incy.exe'
        if($dialog.ShowDialog() -ne 'OK'){exit 0}
        $incyPath=$dialog.FileName
    }
    if($withVpn -and !(Get-Command python.exe -ErrorAction SilentlyContinue)){
        [void][Windows.Forms.MessageBox]::Show('Для списка серверов установи Python 3. Базовое переключение VPN доступно без него.')
    }
}

function Set-Setting($text,$name,$value){
    $flag=if($value){'true'}else{'false'}
    $pattern='(?m)^'+[regex]::Escape($name)+'\s*=\s*(true|false)[ \t]*\r?$'
    if($text -match $pattern){return [regex]::Replace($text,$pattern,"$name = $flag")}
    return [regex]::Replace($text,'(?m)^\[bar\]\r?$',("[bar]"+[Environment]::NewLine+"$name = $flag"))
}
function Set-OrbitShortcut($path,$target,$minimized){
    $link=(New-Object -ComObject WScript.Shell).CreateShortcut($path)
    $link.TargetPath=$target;$link.WorkingDirectory=Split-Path $target
    if($minimized){$link.WindowStyle=7}
    $link.Save()
}
function Set-IncyTray {
    $pref=Join-Path $env:APPDATA 'incy\preferences.json'
    if(!(Test-Path -LiteralPath $pref)){throw 'Сначала один раз открой Incy и закрой через трей.'}
    if(Get-Process incy -ErrorAction SilentlyContinue){throw 'Закрой Incy через трей и повтори установку, чтобы сохранить режим запуска.'}
    $source=[IO.File]::ReadAllText($pref)
    $new=$source
    foreach($key in 'startMinimized','minimizeToTray'){
        $rx='("'+$key+'"\s*:\s*)(true|false)'
        if([regex]::Matches($new,$rx).Count -ne 1){throw 'Эта версия Incy не поддерживает настройки трея.'}
        $new=[regex]::Replace($new,$rx,'$1true')
    }
    $parsed=ConvertFrom-Json -InputObject $new
    if(!$parsed.startMinimized -or !$parsed.minimizeToTray){throw 'Ошибка настройки Incy'}
    if($new -ne $source){
        $tmp=$pref+'.orbit.tmp'
        if(Test-Path $tmp){throw 'Проверь временный файл настроек Incy.'}
        [IO.File]::WriteAllText($tmp,$new,$utf)
        if([IO.File]::ReadAllText($pref) -cne $source){throw 'Настройки Incy изменились. Повтори попытку.'}
        [IO.File]::Replace($tmp,$pref,($pref+'.orbit-'+[DateTime]::UtcNow.Ticks+'.bak'))
    }
}
if(!$TestFolder){
    $other=Get-Process smooth -ErrorAction SilentlyContinue|Where-Object {$_.Path -and $_.Path -ne $live}
    if($other){throw 'Закрой другую редакцию Smooth перед установкой Orbit.'}
    if($startIncy){Set-IncyTray}
}
$null=New-Item -ItemType Directory -Force -Path $profileDir
if(!$TestFolder -and $withHalo){
    & (Join-Path $PSScriptRoot 'Install-HaloBattery.ps1')
}
if(!$TestFolder -and !$SkipTemperature){
    $temperatureTools=Join-Path $profileDir 'update-tools'
    [void][IO.Directory]::CreateDirectory($temperatureTools)
    Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'Install-CoreTemp.ps1') -Destination $temperatureTools -Force
    try { & (Join-Path $temperatureTools 'Install-CoreTemp.ps1') }
    catch { Write-Warning ('CPU temperature setup: '+$_.Exception.Message+'. You can rerun update-tools\Install-CoreTemp.ps1 later.') }
}
$parent=Split-Path $installDir
$null=New-Item -ItemType Directory -Force -Path $parent
$stage=Join-Path $parent ('Orbit-stage-'+[guid]::NewGuid().ToString('N'))
$backup=Join-Path $parent ('Orbit-backup-'+[guid]::NewGuid().ToString('N'))
Copy-Item -LiteralPath '.\bin' -Destination $stage -Recurse
if($withSync){Copy-Item '.\Syncthing.md','.\LAN.txt','.\Server.txt' $stage}
if($withVpn){Copy-Item '.\modules\servers.py' $stage}
Copy-Item '.\LICENSE','.\README.md','.\NOTICE.md' $stage
if((Get-OrbitHash "$stage\smooth.exe") -ne (Get-OrbitHash '.\bin\smooth.exe')){throw 'Copy failed'}
if((Test-Path $live) -and !$TestFolder){
    & $live --quit |Out-Null
    Start-Sleep -Seconds 3
}
$hadConfig=Test-Path $config
if($hadConfig){$raw=[IO.File]::ReadAllText($config)}else{$raw=[IO.File]::ReadAllText((Join-Path $PSScriptRoot 'config.toml'))}
$settings=$raw
if(!$Update -or !$hadConfig){
    $settings=Set-Setting $settings 'show_incy' $withVpn
    $settings=Set-Setting $settings 'show_sync' $withSync
}
if($withHalo){$settings=Set-Setting $settings 'show_halo' $true}
if(Test-Path $installDir){
    if(!(Test-Path $live)){throw 'Найден посторонний каталог на месте установки.'}
    Move-Item -LiteralPath $installDir -Destination $backup
}
try {
    Move-Item -LiteralPath $stage -Destination $installDir
    if($withVpn -and !$Update){[IO.File]::WriteAllText($vpnPath,$incyPath,$utf)}
    if(!$hadConfig -or $raw -cne $settings){[IO.File]::WriteAllText($config,$settings,$utf)}
    if($TestFolder){Write-Output "Staged $edition";exit 0}
    $process=Start-Process -FilePath $live -WorkingDirectory $installDir -PassThru
    Start-Sleep -Seconds 3
    if($process.HasExited){throw 'Orbit не запустился.'}
    if(Test-Path -LiteralPath $backup){Remove-Item -LiteralPath $backup -Recurse -Force -ErrorAction SilentlyContinue}
} catch {
    if(Test-Path $installDir){Move-Item -LiteralPath $installDir -Destination ($stage+'.failed')}
    if(Test-Path $backup){Move-Item -LiteralPath $backup -Destination $installDir}
    if($hadConfig){[IO.File]::WriteAllText($config,$raw,$utf)}
    if(Test-Path $live){Start-Process -FilePath $live}
    throw
}
Set-OrbitShortcut (Join-Path ([Environment]::GetFolderPath('Programs')) 'Smooth Orbit.lnk') $live $false
if(!$Update -and !$TestFolder -and !$SkipTemperature){
    try { & (Join-Path $profileDir 'update-tools\Install-CoreTemp.ps1') -Start }
    catch { Write-Warning ('Core Temp needs Windows administrator approval on first launch: '+$_.Exception.Message) }
}
if(!$Update){
    $run='HKCU:\Software\Microsoft\Windows\CurrentVersion\Run'
    if($atLogin){Set-ItemProperty $run -Name 'Smooth Orbit' -Value ('"'+$live+'"')}
    else{Remove-ItemProperty $run -Name 'Smooth Orbit' -ErrorAction SilentlyContinue}
    $linkPath=Join-Path ([Environment]::GetFolderPath('Startup')) 'Orbit Incy.lnk'
    if($startIncy){Set-OrbitShortcut $linkPath $incyPath $true}
    elseif(Test-Path -LiteralPath $linkPath){Remove-Item -LiteralPath $linkPath}
    if($withSync){
        $guide=if($mode.SelectedIndex -eq 1){'Server.txt'}else{'LAN.txt'}
        Start-Process -FilePath notepad.exe -ArgumentList ('"'+(Join-Path $PSScriptRoot $guide)+'"')
    }
}
