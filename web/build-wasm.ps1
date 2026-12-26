# 喵随 WebAssembly 核心 · 把 web\meow_core 编成 wasm，产物三文件复制到 -OutDir 并打印大小与 sha256。
# 官网由独立仓库维护，默认写入项目根目录的 site\meow。单独验证可指定 -OutDir .\target\meow。
# 脚本自己点源 env.ps1（隔离工具链 + rsproxy 镜像）；缺 wasm32-unknown-unknown target 或版本不匹配的 wasm-bindgen-cli 时自动安装到 .tools\rust。
# 产物：web\meow_core\pkg\meow_core.js / meow_core_bg.wasm / meow_core.d.ts（pkg 已 ignore）。不用 wasm-pack（要 GitHub）。
param(
    [string]$OutDir = (Join-Path (Split-Path -Parent $PSScriptRoot) 'site\meow')
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [Text.UTF8Encoding]::new($false)

# Resolve relative overrides before env.ps1 and Push-Location change the working directory.
$OutDir = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutDir)
$root = Split-Path -Parent $PSScriptRoot                # web\.. = 仓库根
. (Join-Path $root 'env.ps1')
$env:CARGO_TARGET_DIR = Join-Path $root 'target'        # 与桌面版共用仓库根 target\（已 ignore）
$crate = Join-Path $root 'web\meow_core'
Push-Location $crate
try {

    # 1. wasm 目标
    if (-not (@(rustup target list --installed) -contains 'wasm32-unknown-unknown')) {
        Write-Host '==> rustup target add wasm32-unknown-unknown'
        rustup target add wasm32-unknown-unknown
    }

    # 2. wasm-bindgen-cli：版本必须与 Cargo.lock 里的 wasm-bindgen 完全一致
    if (-not (Test-Path 'Cargo.lock')) { cargo generate-lockfile }
    $lock = Get-Content -Raw -Encoding UTF8 'Cargo.lock'
    $m = [regex]::Match($lock, 'name = "wasm-bindgen"\r?\nversion = "([^"]+)"')
    if (-not $m.Success) { throw 'Cargo.lock 里找不到 wasm-bindgen' }
    $version = $m.Groups[1].Value
    $have = ''
    if (Get-Command wasm-bindgen -ErrorAction SilentlyContinue) {
        $ErrorActionPreference = 'Continue'
        $have = ((& wasm-bindgen --version 2>$null) -join '').Trim()
        $ErrorActionPreference = 'Stop'
    }
    if ($have -ne "wasm-bindgen $version") {
        Write-Host "==> cargo install wasm-bindgen-cli --version $version --locked（当前：$have）"
        # CLI 的依赖（windows-link / getrandom ≥ 0.4 等）在 gnu 主机上要靠 dlltool + 汇编器现场生成 raw-dylib 导入库，
        # 而 rustup 的 gnu 工具链没有汇编器（gcc 只是链接器驱动，装不了）；所以 gnu 主机改用隔离 rustup 里的 msvc 工具链
        # 编译 CLI（需要机器上有 VS 的 MSVC + Windows SDK），cargo install 仍进 .tools\rust\cargo\bin。
        $hostTriple = (rustc -vV | Where-Object { $_ -match '^host: ' } | ForEach-Object { $_.Substring(6) })
        if ($hostTriple -like '*-pc-windows-gnu') {
            $msvc = 'stable-x86_64-pc-windows-msvc'
            if (-not (@(rustup toolchain list) -match $msvc)) {
                Write-Host "==> rustup toolchain install $msvc --profile minimal"
                rustup toolchain install $msvc --profile minimal
                if ($LASTEXITCODE -ne 0) { throw "rustup toolchain install $msvc 失败（exit $LASTEXITCODE）" }
            }
            cargo +$msvc install wasm-bindgen-cli --version $version --locked
        } else {
            cargo install wasm-bindgen-cli --version $version --locked
        }
        if ($LASTEXITCODE -ne 0) { throw "cargo install wasm-bindgen-cli $version 失败（exit $LASTEXITCODE）" }
    } else {
        Write-Host "==> wasm-bindgen-cli $version 已就位"
    }

    # 3. 编译 + 生成 glue（--target web：原生 ES module）
    Write-Host '==> cargo build --release --target wasm32-unknown-unknown --locked'
    cargo build --release --target wasm32-unknown-unknown --locked
    if ($LASTEXITCODE -ne 0) { throw "cargo build 失败（exit $LASTEXITCODE）" }
    $wasm = Join-Path $env:CARGO_TARGET_DIR 'wasm32-unknown-unknown\release\meow_core.wasm'
    $pkg = Join-Path $crate 'pkg'
    wasm-bindgen --target web --out-dir $pkg $wasm
    if ($LASTEXITCODE -ne 0) { throw "wasm-bindgen 失败（exit $LASTEXITCODE）" }

    # 4. 三文件复制到 -OutDir，打印大小与 sha256
    $files = 'meow_core.js', 'meow_core_bg.wasm', 'meow_core.d.ts'
    New-Item -ItemType Directory -Force $OutDir | Out-Null
    foreach ($f in $files) { Copy-Item (Join-Path $pkg $f) (Join-Path $OutDir $f) -Force }
    Write-Host "==> 产物 -> $OutDir"
    foreach ($f in $files) {
        $p = Join-Path $OutDir $f
        '{0,-18} {1,10} B  sha256 {2}' -f $f, (Get-Item $p).Length, (Get-FileHash -Algorithm SHA256 $p).Hash.ToLower()
    }

} finally {
    Pop-Location
}
