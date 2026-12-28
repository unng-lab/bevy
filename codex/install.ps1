param([string]$Project)
$ErrorActionPreference = 'Stop'
$python = (Get-Command python -CommandType Application | Select-Object -First 1).Source
$plugin = Join-Path $PSScriptRoot 'plugins/bevy-mcp'
$launcher = (Resolve-Path "$plugin/scripts/launch.py").Path
& $python -I -c 'import tomllib'
if ($LASTEXITCODE) { throw 'Python 3.11+ required' }
if ($Project) {
    & $python -I $launcher --register $Project
    if ($LASTEXITCODE) { throw 'Cannot register project' }
}
$config = @{mcpServers = @{'bevy-game' = @{
    command = $python
    args = @('-I', $launcher)
    startup_timeout_sec = 30
    tool_timeout_sec = 120
}}}
[IO.File]::WriteAllText("$plugin/.mcp.json", ($config | ConvertTo-Json -Depth 6))
codex plugin marketplace add $PSScriptRoot
if ($LASTEXITCODE) { throw 'Cannot register bevy-local' }
codex plugin add bevy-mcp@bevy-local
if ($LASTEXITCODE) { throw 'Cannot install bevy-mcp' }
