# 燕随开发环境（Windows）。点源加载：. .\env.ps1
# Rust 工具链隔离在本目录 .tools\rust 下（rustup-init --no-modify-path 安装），不改系统 PATH；删掉 .tools 即卸干净。
$root = Split-Path -Parent $MyInvocation.MyCommand.Path
$tools = Join-Path $root '.tools\rust'
$env:RUSTUP_HOME = Join-Path $tools 'rustup'; $env:CARGO_HOME = Join-Path $tools 'cargo'
$env:RUSTUP_DIST_SERVER = 'https://rsproxy.cn'; $env:RUSTUP_UPDATE_ROOT = 'https://rsproxy.cn/rustup'
$env:PATH = "$(Join-Path $tools 'cargo\bin');$env:PATH"
New-Item -ItemType Directory -Force $env:CARGO_HOME | Out-Null
$cfg = Join-Path $env:CARGO_HOME 'config.toml'
if (-not (Test-Path $cfg)) { [IO.File]::WriteAllText($cfg, "[source.crates-io]`nreplace-with = 'rsproxy-sparse'`n[source.rsproxy-sparse]`nregistry = `"sparse+https://rsproxy.cn/index/`"`n", (New-Object Text.UTF8Encoding $false)) }
Set-Location $root
Write-Host ("燕随 env: " + (rustc --version) + " | " + (cargo --version)) -ForegroundColor Cyan
