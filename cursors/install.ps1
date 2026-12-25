$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'skin.ps1')
Invoke-Skin -Install
Write-Host '小鱼干指针已安装。' -ForegroundColor Green
