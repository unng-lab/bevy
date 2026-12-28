$ErrorActionPreference = 'Stop'
codex plugin marketplace add $PSScriptRoot
if ($LASTEXITCODE) { throw 'Cannot register bevy-local' }
codex plugin add bevy-mcp@bevy-local
if ($LASTEXITCODE) { throw 'Cannot install bevy-mcp' }
