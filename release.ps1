# Run from the project checkout. Without -Publish this only tests and builds.
param([switch]$Publish)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'env.ps1')

function Invoke-ReleaseGit {
    $result = git @args
    if ($LASTEXITCODE -ne 0) { throw "git $args failed" }
    $result
}

$version = (Select-String -Path Cargo.toml -Pattern '^version = "(\d+\.\d+\.\d+)"$').Matches.Groups[1].Value
$tag = "v$version"
if (-not $version -or -not (Select-String -Path CHANGELOG.md -Pattern "^## $([regex]::Escape($tag))$")) {
    throw 'Missing numeric version or matching CHANGELOG.md entry'
}
$head = Invoke-ReleaseGit rev-parse HEAD
if ($Publish -and (Invoke-ReleaseGit status --porcelain)) { throw 'Commit or set aside local changes first' }
cargo test --locked --offline
if ($LASTEXITCODE) { throw 'Desktop tests failed' }
cargo build --release --locked --offline
if ($LASTEXITCODE) { throw 'Desktop build failed' }
cargo test --locked --offline --manifest-path web/meow_core/Cargo.toml --target-dir target
if ($LASTEXITCODE) { throw 'Web tests failed' }
& .\web\build-wasm.ps1 -OutDir .\target\meow
if ($LASTEXITCODE) { throw 'Web build failed' }
if (-not $Publish) { Write-Host "Checks passed for $tag. No tag pushed."; return }
& .\web\sign-update.ps1

$remote = Invoke-ReleaseGit remote get-url --push origin
if ($remote -notmatch '^(git@github\.com:|https://github\.com/)sixtolink/cursor-follow(\.git)?$') {
    throw "Unexpected GitHub push remote"
}
$main = Invoke-ReleaseGit ls-remote --exit-code $remote refs/heads/main
if ((Invoke-ReleaseGit branch --show-current) -ne 'main' -or (Invoke-ReleaseGit rev-parse HEAD) -ne $head -or
    ($main -split '\s')[0] -ne $head -or (Invoke-ReleaseGit status --porcelain)) {
    throw 'Publish requires clean main at the tested commit on GitHub'
}
if ((Invoke-ReleaseGit ls-remote $remote "refs/tags/$tag") -or (Invoke-ReleaseGit tag --list $tag)) {
    throw "$tag already exists. Check Actions before retrying. Never move a published tag."
}
Invoke-ReleaseGit tag -a $tag $head -m "MeowFollow $tag"
Invoke-ReleaseGit -c push.followTags=false push origin "refs/tags/$tag"
Write-Host "Check https://github.com/sixtolink/cursor-follow/actions/workflows/release.yml before deploying the site."
