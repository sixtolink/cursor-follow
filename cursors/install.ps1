$dst = Join-Path $env:LOCALAPPDATA 'Cursors\Xiaoyugan'
New-Item -ItemType Directory -Force $dst | Out-Null
Copy-Item (Join-Path $PSScriptRoot '*.ani') $dst -Force
$map = [ordered]@{ Arrow='arrow.ani'; Help='help.ani'; AppStarting='appstarting.ani'; Wait='wait.ani'; Cross='crosshair.ani'; IBeam='ibeam.ani'; Nol='nolo.ani'; SizeAll='sizeall.ani'; SizeNESW='sizenesw.ani'; SizeNS='sizens.ani'; SizeNWSE='sizenwse.ani'; SizeWE='sizewe.ani'; Hand='hand.ani'; Pin='pin.ani'; Person='person.ani'; Handwriting='handwriting.ani' }
$key = 'HKCU:\Control Panel\Cursors'
foreach ($k in $map.Keys) { Set-ItemProperty -Path $key -Name $k -Value (Join-Path $dst $map[$k]) }
Set-ItemProperty -Path $key -Name '(default)' -Value '小鱼干'; Set-ItemProperty -Path $key -Name 'Scheme Source' -Value 1 -Type DWord; Set-ItemProperty -Path $key -Name 'CursorBaseSize' -Value 48 -Type DWord
New-Item -Path 'HKCU:\Software\Microsoft\Accessibility' -Force | Out-Null; Set-ItemProperty -Path 'HKCU:\Software\Microsoft\Accessibility' -Name 'CursorType' -Value 3 -Type DWord; Set-ItemProperty -Path 'HKCU:\Software\Microsoft\Accessibility' -Name 'CursorSize' -Value 2 -Type DWord
Add-Type -Namespace Win32 -Name Native -MemberDefinition '[DllImport("user32.dll")] public static extern bool SystemParametersInfo(uint a, uint b, IntPtr p, uint f);'
[Win32.Native]::SystemParametersInfo(0x57, 0, [IntPtr]::Zero, 3) | Out-Null
Write-Host '小鱼干指针已安装并生效。' -ForegroundColor Green
