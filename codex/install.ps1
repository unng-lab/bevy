$ErrorActionPreference = 'Stop'
Push-Location "$PSScriptRoot/.."
try {
    $metadata = cargo metadata --format-version 1 --no-deps
    if ($LASTEXITCODE) { throw 'Cannot inspect the Bevy workspace' }
    $target = ($metadata | ConvertFrom-Json).target_directory
    $events = cargo build -p bevy_mcp --example bevy_engine --message-format=json-render-diagnostics
    if ($LASTEXITCODE) { throw 'Cannot build bevy_engine' }
    $exe = $events | ForEach-Object { $_ | ConvertFrom-Json } |
        Where-Object { $_.target.name -eq 'bevy_engine' -and $_.executable } |
        Select-Object -ExpandProperty executable -First 1
    if (!$exe) { throw 'Missing bevy_engine executable' }
    $catalog = Join-Path $target 'bevy-engine-metadata.json'
    [IO.File]::WriteAllText($catalog, $metadata)
    $config = @{mcpServers = @{'bevy-engine' = @{
        command = $exe
        args = @($catalog)
        cwd = (Get-Location).Path
    }}}
    [IO.File]::WriteAllText("$PSScriptRoot/plugins/bevy-mcp/.mcp.json", ($config | ConvertTo-Json -Depth 6))
} finally {
    Pop-Location
}
codex plugin marketplace add $PSScriptRoot
if ($LASTEXITCODE) { throw 'Cannot register bevy-local' }
codex plugin add bevy-mcp@bevy-local
if ($LASTEXITCODE) { throw 'Cannot install bevy-mcp' }
