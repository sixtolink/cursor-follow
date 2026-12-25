$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'skin.ps1')
Invoke-Skin
Write-Host '已还原首次安装前的指针。' -ForegroundColor Green
