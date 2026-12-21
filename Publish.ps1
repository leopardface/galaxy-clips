$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath $PSScriptRoot
function Run-Git { & git @args; if ($LASTEXITCODE) {throw 'Git command failed. See the message above.'} }
if (!(Get-Command git -ErrorAction SilentlyContinue) -or !(Get-Command gh -ErrorAction SilentlyContinue)) {throw 'Install Git for Windows and GitHub CLI, then reopen PUBLISH.cmd.'}
gh auth status
if ($LASTEXITCODE) { gh auth login --web --git-protocol https --scopes workflow; if ($LASTEXITCODE) {throw 'GitHub login required'} }
$owner = gh api user --jq .login
if ($LASTEXITCODE -or !$owner) {throw 'Cannot read GitHub account'}
if (!(Test-Path .git)) {Run-Git init -b main}
$remote = $null
if ((git remote) -contains "origin") { $remote = git remote get-url origin }
if (!$remote) {
    $name = Read-Host "New PUBLIC repository name under $owner [GalaxyClips]"
    if (!$name) {$name='GalaxyClips'}
    if ($name -notmatch '^[a-zA-Z0-9_-]+$') {throw 'Invalid repository name'}
    $repo = "$owner/$name"
    if ((Read-Host "Type PUBLIC to publish this source code and assets at https://github.com/$repo") -cne 'PUBLIC') {exit}
    gh repo create $repo --public
    if ($LASTEXITCODE) {throw 'Could not create a new repository. No changes pushed.'}
    Run-Git remote add origin "https://github.com/$repo.git"
} else {
    if ($remote -notmatch '^https://github.com/([a-zA-Z0-9_-]+/[a-zA-Z0-9_.-]+)$') {throw 'Expected an HTTPS GitHub remote'}
    $repo = $Matches[1] -replace '\.git$',''
}
Run-Git add -- AGENTS.md Assets src .github .gitignore Cargo.lock Cargo.toml BUILD.cmd PUBLISH.cmd Publish.ps1 Runtime.ps1 Setup.nsi LICENSE README.md
Run-Git diff --cached --stat
if ((Read-Host "Push these changes to $repo main? Type YES") -cne 'YES') {exit}
git diff --cached --quiet
if ($LASTEXITCODE -eq 1) {Run-Git -c "user.name=$owner" -c "user.email=$owner@users.noreply.github.com" commit -m "Update Galaxy Clips Rust"}
Run-Git -c 'credential.helper=' -c 'credential.helper=!gh auth git-credential' push -u origin HEAD:main
$configDir = Join-Path $env:APPDATA 'GalaxyClips'
New-Item -ItemType Directory -Path $configDir -Force | Out-Null
$settings = Join-Path $configDir 'update-repository.txt'
if (!(Test-Path $settings)) {
    [IO.File]::WriteAllText($settings,$repo)
    Write-Host 'Saved the repository for Galaxy Clips. Reopen the app to load it.'
}
Write-Host "Update repository: https://github.com/$repo"
Write-Host 'The push starts the release workflow automatically. Check the Actions page for the result.'
Start-Process "https://github.com/$repo/actions"
