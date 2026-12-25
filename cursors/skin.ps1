# Windows PowerShell 5.1. Only these cursor roles and the two scheme labels are managed.
$ErrorActionPreference = 'Stop'
$Roles = [ordered]@{
    Arrow='arrow.ani'; Help='help.ani'; AppStarting='appstarting.ani'; Wait='wait.ani'
    Crosshair='crosshair.ani'; IBeam='ibeam.ani'; No='nolo.ani'; SizeAll='sizeall.ani'
    SizeNESW='sizenesw.ani'; SizeNS='sizens.ani'; SizeNWSE='sizenwse.ani'; SizeWE='sizewe.ani'
    Hand='hand.ani'; Pin='pin.ani'; Person='person.ani'; NWPen='handwriting.ani'; UpArrow='uparrow.ani'
}
$Names = @($Roles.Keys) + @('', 'Scheme Source')

if (-not ('LittleFish.Native' -as [type])) {
    Add-Type -Namespace LittleFish -Name Native -MemberDefinition @'
[DllImport("user32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
public static extern IntPtr LoadCursorFromFile(string path);
[DllImport("user32.dll")] public static extern bool DestroyCursor(IntPtr cursor);
[DllImport("user32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
public static extern bool SystemParametersInfo(uint action, uint param, IntPtr data, uint flags);
'@
}

function Sync-Pointers {
    # SPI_SETCURSORS: reload the user scheme; never set individual system cursors.
    if (-not [LittleFish.Native]::SystemParametersInfo(0x57, 0, [IntPtr]::Zero, 2)) {
        throw 'Windows 未能重新加载指针。'
    }
}

function Read-Values($Key) {
    $present = $Key.GetValueNames()
    foreach ($name in $Names) {
        $kind = 'Missing'
        $value = $null
        if ($present -contains $name) {
            $kind = [string]$Key.GetValueKind($name)
            if ($kind -notin 'String','ExpandString','DWord') { throw "无法备份指针类型 $name ($kind)" }
            $value = $Key.GetValue($name, $null, 'DoNotExpandEnvironmentNames')
        }
        [pscustomobject]@{ Name=$name; Kind=$kind; Value=$value }
    }
}

function Read-Backup($Path) {
    try {
        $items = [IO.File]::ReadAllText($Path) | ConvertFrom-Json
        if ($items.Count -ne $Names.Count) { throw '数量不符' }
        for ($i=0; $i -lt $Names.Count; $i++) {
            $item = $items[$i]
            if ($item.Name -isnot [string] -or $item.Name -cne $Names[$i]) { throw '角色不符' }
            switch ($item.Kind) {
                Missing { if ($null -ne $item.Value) { throw '未设置的值' } }
                DWord {
                    if ($item.Value -isnot [int] -and $item.Value -isnot [long]) { throw '数值格式' }
                    $item.Value = [int]$item.Value
                }
                { $_ -in 'String','ExpandString' } { if ($item.Value -isnot [string]) { throw '路径格式' } }
                default { throw '类型不符' }
            }
        }
        $items
    } catch { throw "没有可用的原指针备份（$Path），未更改设置。$_" }
}

function Write-Values($Key, $Items) {
    foreach ($item in $Items) {
        if ($item.Kind -eq 'Missing') { $Key.DeleteValue($item.Name, $false) }
        else { $Key.SetValue($item.Name, $item.Value, $item.Kind) }
    }
    $Key.Flush()
    Sync-Pointers
}

function Copy-Validated($Source, $Folder) {
    [void][IO.Directory]::CreateDirectory($Folder)
    foreach ($name in $Roles.Keys) {
        $file = $Roles[$name]
        $path = Join-Path $Folder $file
        [IO.File]::Copy((Join-Path $Source $file), $path)
        $handle = [LittleFish.Native]::LoadCursorFromFile($path)
        if ($handle -eq [IntPtr]::Zero) { throw "指针无法加载：$file" }
        [void][LittleFish.Native]::DestroyCursor($handle)
        [pscustomobject]@{ Name=$name; Kind='String'; Value=$path }
    }
    [pscustomobject]@{ Name=''; Kind='String'; Value='小鱼干' }
    [pscustomobject]@{ Name='Scheme Source'; Kind='DWord'; Value=1 }
}

function Remove-SkinFiles($Folder) {
    # Never recursively remove a user directory; only remove our role files.
    try {
        foreach ($file in $Roles.Values) { [IO.File]::Delete((Join-Path $Folder $file)) }
        [IO.Directory]::Delete($Folder)
    } catch { Write-Warning "旧文件未完全清理：$Folder。$_" }
}

function Set-Skin($Key, $Root, [switch]$Install, $Source=$PSScriptRoot) {
    $backup = Join-Path $Root 'original.json'
    $first = $Install -and -not (Test-Path -LiteralPath $backup)
    $before = @(Read-Values $Key)
    if ($first -and ($before | Where-Object { ([string]$_.Value).StartsWith("$Root\ani-", [StringComparison]::OrdinalIgnoreCase) })) {
        throw '当前方案正在使用小鱼干，但找不到原指针备份。请先恢复 original.json。'
    }
    if (-not $first) { $original = @(Read-Backup $backup) }
    $newFolder = $null
    $saved = $false
    $writing = $false
    try {
        if ($Install) {
            # Separate generations: a failed upgrade cannot damage the previous files.
            $newFolder = Join-Path $Root ('ani-' + [guid]::NewGuid().ToString('N'))
            $target = @(Copy-Validated $Source $newFolder)
            if ($first) {
                $temp = Join-Path $newFolder original.tmp
                [IO.File]::WriteAllText($temp, (ConvertTo-Json -InputObject $before))
                [void](Read-Backup $temp)
                [IO.File]::Move($temp, $backup)  # atomic, never replaces a prior backup
                $saved = $true
            }
        } else { $target = $original }
        $writing = $true
        Write-Values $Key $target
        if (-not $Install) { [IO.File]::Delete($backup) }
    } catch {
        $errorBeforeRollback = $_
        if ($writing) {
            try { Write-Values $Key $before }
            catch { throw "操作失败：$errorBeforeRollback；回滚也失败，已保留原备份 $backup，请重试卸载。$_" }
        }
        if ($saved) { [IO.File]::Delete($backup) }
        if ($newFolder -and [IO.Directory]::Exists($newFolder)) { Remove-SkinFiles $newFolder }
        throw $errorBeforeRollback
    }

    # Retire our old generation only after a successful reload. Never touch older
    # third-party directories or delete anything referenced by the saved scheme.
    if (-not $first) {
        $oldArrow = $before[0].Value
        if ($oldArrow -and $oldArrow -match '\\ani-[0-9a-f]{32}\\arrow\.ani$') {
            $old = [IO.Path]::GetDirectoryName($oldArrow)
            if ([IO.Path]::GetDirectoryName($old) -eq $Root -and
                -not ($original | Where-Object { ([string]$_.Value).StartsWith($old, [StringComparison]::OrdinalIgnoreCase) })) {
                Remove-SkinFiles $old
            }
        }
    }
}

function Invoke-Skin([switch]$Install) {
    $root = Join-Path $env:LOCALAPPDATA 'Cursors\Xiaoyugan'
    [void][IO.Directory]::CreateDirectory($root)
    $lock = [IO.File]::Open((Join-Path $root '.lock'), 'OpenOrCreate', 'ReadWrite', 'None')
    try {
        $key = [Microsoft.Win32.Registry]::CurrentUser.OpenSubKey('Control Panel\Cursors', $true)
        if (-not $key) { throw '无法打开当前用户指针配置。' }
        try { Set-Skin $key $root -Install:$Install } finally { $key.Dispose() }
    } finally { $lock.Dispose() }
}
