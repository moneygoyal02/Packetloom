# Compile the production assets plus the page-clock probe as a separate executable.
# Run pnpm build first. Use only with measure-desktop.ps1 -Scenario List.
. (Join-Path $PSScriptRoot 'common.ps1')
Assert-ProgramNotRunning
$root = Get-RepositoryRoot
$target = Join-Path $root 'target'
$work = Join-Path $target ('tmp\list-build-' + [guid]::NewGuid().ToString('N'))
$null = New-Item -ItemType Directory -Path $work
$utf8 = [Text.UTF8Encoding]::new($false)
$release = Get-ProgramPath
$original = (Get-FileHash -LiteralPath $release).Hash
$source = Join-Path $root 'apps\desktop\src-tauri'
$copy = Join-Path $work 'src-tauri'
$null = New-Item -ItemType Directory -Path $copy
foreach ($part in 'src','icons','capabilities','build.rs','tauri.conf.json') {
    Copy-Item -LiteralPath (Join-Path $source $part) -Destination $copy -Recurse
}
Copy-Item -LiteralPath (Join-Path $root 'apps\desktop\dist') -Destination $work -Recurse
Copy-Item -LiteralPath (Join-Path $PSScriptRoot 'list-measure.js') -Destination (Join-Path $work 'dist')
$index = Join-Path $work 'dist\index.html'
$html = [IO.File]::ReadAllText($index)
[IO.File]::WriteAllText($index, $html.Replace('</body>', '<script type="module" src="/list-measure.js"></script></body>'), $utf8)
$main = Join-Path $copy 'src\main.rs'
$guard = @'
    if !diagnostics_allowed || launch.folders.is_none() {
        eprintln!("--folders needs a folder for the list benchmark");
        return ExitCode::FAILURE;
    }
    shell::run(launch, clock)
'@
$code = [IO.File]::ReadAllText($main)
if (-not $code.Contains('    shell::run(launch, clock)')) { throw 'Benchmark guard cannot be applied.' }
[IO.File]::WriteAllText($main, $code.Replace('    shell::run(launch, clock)', $guard), $utf8)
$library = [IO.File]::ReadAllText((Join-Path $root 'Cargo.toml'))
$library = $library.Substring($library.IndexOf('[workspace.package]'))
$library = $library.Replace('path = "', ('path = "' + $root.Replace('\','/') + '/'))
$manifest = [IO.File]::ReadAllText((Join-Path $source 'Cargo.toml')).Replace('name = "dlm-desktop"','name = "dlm-list-bench"').Replace('name = "packetloom"','name = "packetloom-list-bench"')
$manifest += "`n[workspace]`nresolver = `"3`"`n" + $library
$manifestPath = Join-Path $copy 'Cargo.toml'
[IO.File]::WriteAllText($manifestPath, $manifest, $utf8)
Copy-Item -LiteralPath (Join-Path $root 'Cargo.lock') -Destination $copy
Push-Location $root
try {
    & cargo build --offline --release --features tauri/custom-protocol --manifest-path $manifestPath --target-dir $target
    if ($LASTEXITCODE) { throw 'List benchmark build failed.' }
    if ((Get-FileHash -LiteralPath $release).Hash -ne $original) { throw 'Release changed.' }
    Write-Host 'Normal desktop binary unchanged.'
} finally {
    Pop-Location
}
