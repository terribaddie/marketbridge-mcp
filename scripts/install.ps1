$ErrorActionPreference = "Stop"

if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    throw "Rust is not installed. Install it from https://rustup.rs/ and reopen PowerShell."
}

$ProjectRoot = Split-Path -Parent $PSScriptRoot
Push-Location $ProjectRoot
try {
    cargo build --release
    $Executable = (Resolve-Path ".\target\release\marketbridge-mcp.exe").Path
    $Escaped = $Executable.Replace("\", "\\")
    Write-Host "`nBuilt successfully: $Executable" -ForegroundColor Green
    Write-Host "`nClaude Desktop config:`n"
    Write-Host @"
{
  "mcpServers": {
    "marketbridge-mcp": {
      "command": "$Escaped",
      "args": ["--transport", "stdio"]
    }
  }
}
"@
}
finally {
    Pop-Location
}
