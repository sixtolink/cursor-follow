$key = 'HKCU:\Control Panel\Cursors'
foreach ($n in 'Arrow','Help','AppStarting','Wait','Cross','IBeam','Nol','SizeAll','SizeNESW','SizeNS','SizeNWSE','SizeWE','Hand','Pin','Person','Handwriting') { Set-ItemProperty -Path $key -Name $n -Value '' }
Set-ItemProperty -Path $key -Name '(default)' -Value ''; Set-ItemProperty -Path $key -Name 'Scheme Source' -Value 0 -Type DWord; Set-ItemProperty -Path $key -Name 'CursorBaseSize' -Value 32 -Type DWord
$a = 'HKCU:\Software\Microsoft\Accessibility'; Set-ItemProperty -Path $a -Name 'CursorType' -Value 0 -Type DWord; Set-ItemProperty -Path $a -Name 'CursorSize' -Value 1 -Type DWord
Add-Type -Namespace Win32 -Name Native -MemberDefinition '[DllImport("user32.dll")] public static extern bool SystemParametersInfo(uint a, uint b, IntPtr p, uint f);'
[Win32.Native]::SystemParametersInfo(0x57, 0, [IntPtr]::Zero, 3) | Out-Null
Remove-Item (Join-Path $env:LOCALAPPDATA 'Cursors\Xiaoyugan') -Recurse -Force -ErrorAction SilentlyContinue
Write-Host '已恢复 Windows 默认指针。' -ForegroundColor Green
