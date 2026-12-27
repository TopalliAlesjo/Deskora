# Opens the real viewer against a simulated local VNC server and saves a screenshot in shots/.
# The server runs in PowerShell, so the check does not create one more unsigned executable.
[CmdletBinding()]
param(
    [switch]$Compact,
    [string]$Viewer
)
$ErrorActionPreference = 'Stop'

function Read-Bytes($Stream, [int]$Count) {
    $buffer = New-Object byte[] $Count
    $offset = 0
    while ($offset -lt $Count) {
        $read = $Stream.Read($buffer, $offset, $Count - $offset)
        if ($read -eq 0) { throw [IO.EndOfStreamException]::new() }
        $offset += $read
    }
    return , $buffer
}
function Write-Bytes($Stream, [byte[]]$Data) { $Stream.Write($Data, 0, $Data.Length) }
function ConvertTo-Bytes16([int[]]$Values) {
    foreach ($value in $Values) { [byte]($value -shr 8); [byte]($value -band 255) }
}
# Tight encoding (7), solid color.
function New-Rectangle([int]$X, [int]$Y, [int]$W, [int]$H, [byte[]]$Color) {
    [byte[]]((ConvertTo-Bytes16 $X, $Y, $W, $H) + (0, 0, 0, 7, 0x80) + $Color)
}

$root = [IO.Path]::GetFullPath((Join-Path $PSScriptRoot '..'))
if (!$Viewer) { $Viewer = Join-Path $root 'target/debug/deskora.exe' }
$viewerPath = [IO.Path]::GetFullPath($Viewer)
if (!(Test-Path -LiteralPath $viewerPath)) { throw "Build the viewer first: $viewerPath" }
$name = if ($Compact) { 'connected-compact.png' } else { 'connected.png' }
$screenshot = Join-Path $root "shots/$name"
$started = Get-Date

$first = @(
    (New-Rectangle 0 0 800 450 (28, 77, 79)),
    (New-Rectangle 120 65 560 320 (246, 248, 249)),
    (New-Rectangle 120 65 560 35 (225, 232, 232)),
    (New-Rectangle 150 128 210 24 (17, 112, 104)),
    (New-Rectangle 150 173 445 9 (176, 190, 192)),
    (New-Rectangle 150 287 180 49 (17, 112, 104))
)
$listener = [Net.Sockets.TcpListener]::new([Net.IPAddress]::Loopback, 0)
$listener.Start()
$process = $null
$client = $null
try {
    $arguments = @('--connect', '127.0.0.1', '--port', $listener.LocalEndpoint.Port)
    if ($Compact) { $arguments += '--screenshot-size', '580', '520' }
    $arguments += '--screenshot', "`"$screenshot`""
    $process = Start-Process -FilePath $viewerPath -ArgumentList $arguments -PassThru
    $null = $process.Handle # Keeps the exit code available.
    $accept = $listener.AcceptTcpClientAsync()
    if (!$accept.Wait(10000)) { throw 'The viewer did not connect.' }
    $client = $accept.Result
    $client.ReceiveTimeout = 10000
    $stream = $client.GetStream()

    Write-Bytes $stream ([Text.Encoding]::ASCII.GetBytes("RFB 003.008`n"))
    $null = Read-Bytes $stream 12
    Write-Bytes $stream (1, 1)
    $null = Read-Bytes $stream 1
    Write-Bytes $stream (0, 0, 0, 0)
    $null = Read-Bytes $stream 1
    $title = [Text.Encoding]::ASCII.GetBytes('Verifica VNC Rust')
    Write-Bytes $stream ((ConvertTo-Bytes16 800, 450) +
        (32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0, 0, 0, 0) + (0, 0, 0, $title.Length) + $title)
    $null = Read-Bytes $stream 20
    $header = Read-Bytes $stream 4
    $null = Read-Bytes $stream (($header[2] * 256 + $header[3]) * 4)

    $frame = 0
    $deadline = (Get-Date).AddSeconds(15)
    try {
        while ((Get-Date) -lt $deadline) {
            $null = Read-Bytes $stream 10
            if ($frame -eq 0) {
                $rectangles = $first
            } else {
                $shade = if ($frame % 2) { 50, 140, 130 } else { 72, 180, 156 }
                $rectangles = , (New-Rectangle 700 400 80 30 $shade)
            }
            $message = [Collections.Generic.List[byte]]::new()
            $message.AddRange([byte[]]((0, 0) + (ConvertTo-Bytes16 $rectangles.Count)))
            foreach ($rectangle in $rectangles) { $message.AddRange([byte[]]$rectangle) }
            Write-Bytes $stream $message.ToArray()
            $frame++
            Start-Sleep -Milliseconds 20
        }
    } catch {
        # The viewer closes the connection once the screenshot is saved.
        if (!($_.Exception.GetBaseException() -is [IO.IOException]) -and
            !($_.Exception.GetBaseException() -is [Net.Sockets.SocketException])) { throw }
    }
    if (!$process.WaitForExit(5000)) { throw 'Screenshot timeout.' }
    if ($process.ExitCode -ne 0) { throw "The viewer ended with code $($process.ExitCode)." }
    $file = Get-Item -LiteralPath $screenshot
    if ($file.LastWriteTime -lt $started -or $file.Length -le 10000) { throw 'Screenshot missing or empty.' }
    "OK: viewer connected, $frame updates shown, clean exit. $($file.FullName)"
} finally {
    if ($client) { $client.Dispose() }
    $listener.Stop()
    if ($process -and !$process.HasExited) { $process.Kill() }
}
