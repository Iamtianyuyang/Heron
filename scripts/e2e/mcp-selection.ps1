#requires -Version 7.4
# Two real MCP clients, real GPUI window, no model inference. Run in a new pwsh.
param(
    [Parameter(Mandatory)][string]$Sample,
    [Parameter(Mandatory)][string]$BinaryDirectory,
    [ValidateSet('sdk', 'codex')][string]$Client = 'sdk',
    [string]$Python = 'python3.12',
    [string]$Codex = 'codex.exe',
    [string]$EvidenceRoot = '',
    [switch]$Fullscreen,
    [switch]$FiveSteps
)
$ErrorActionPreference = 'Stop'
. (Join-Path $PSScriptRoot 'win-input.ps1')
$root = Split-Path -Parent (Split-Path -Parent $PSScriptRoot)
if (-not $EvidenceRoot) { $EvidenceRoot = Join-Path $root 'tmp/dev' }
$exe = (Resolve-Path -LiteralPath "$BinaryDirectory/heron-gpui.exe").Path
$server = (Resolve-Path -LiteralPath "$BinaryDirectory/heron-mcp.exe").Path
$pythonExe = (Get-Command -CommandType Application $Python -ErrorAction Stop | Select-Object -First 1).Source
if ($Client -eq 'codex') { $codexExe = (Get-Command -CommandType Application $Codex -ErrorAction Stop | Select-Object -First 1).Source }
$run = [IO.Path]::GetFullPath((Join-Path $EvidenceRoot "mcp-$Client-$([guid]::NewGuid().ToString('N'))"))
$project = Join-Path $run 'DDPM'
$data = Join-Path $run 'profile'
$appProc = $null
$driver = $null
$hwnd = [IntPtr]::Zero
$fixtures = @{
    'project.yaml' = '7386C2C6CDDED9F937E33A0AA0C4E9BC8905C0BBC48F4A263BAF21547CD46B42'
    'papers/ddpm.pdf' = 'AEE5E07A802E8DFD2A386374C94FD61D1D056CB7E1E0FEC4F28E8120FF5D8505'
    'code/diffusion_tf/diffusion_utils.py' = 'CD3B4C790D0803C2AE2BD6722E12500BD82E6CF699E5AF2DD5D6FC7F5BC6ECEE'
}
New-Item -ItemType Directory -Path $data, "$run/temp" | Out-Null
if ($FiveSteps) {
    # Make three independently verified outer blocks without importing
    # annotations or a database from the supplied project.
    & $pythonExe -I -B "$PSScriptRoot/ddpm-focus.py" --outer-only "$Sample/papers/ddpm.pdf" "$Sample/code" $project
    if ($LASTEXITCODE) { throw 'Could not build the DDPM outer frames' }
} else {
    New-Item -ItemType Directory -Path "$project/theory", "$project/papers", "$project/code/diffusion_tf" | Out-Null
}
foreach ($relative in $fixtures.Keys) {
    $src = Join-Path $Sample $relative
    if ((Get-FileHash -LiteralPath $src).Hash -ne $fixtures[$relative]) { throw "Unexpected DDPM fixture - $relative" }
    if (!$FiveSteps) { Copy-Item -LiteralPath $src -Destination (Join-Path $project $relative) }
}
Write-Host "Evidence directory $run"

function Start-SelectionWindow {
    $environment = @{
        HERON_DATA_DIR = $data
        HERON_CODE_MEMORY_CACHE_DIR = "$run/cache"
        CBM_RUNTIME_DIR = "$run/cache"
        HERON_MCP_SIGNING_KEY = $null
        TEMP = "$run/temp"
        TMP = "$run/temp"
    }
    $script:appProc = Start-Process -FilePath $exe -ArgumentList ('"' + $project + '"') -Environment $environment -WindowStyle Hidden -PassThru
    $until = (Get-Date).AddSeconds(45)
    do {
        if ($appProc.HasExited) { throw "Heron exited with code $($appProc.ExitCode)" }
        $script:hwnd = [HeronTest.Window]::Find($appProc.Id)
        if ($hwnd -ne [IntPtr]::Zero -and (Test-Path -LiteralPath "$data/heron.db")) {
            if ($Fullscreen) {
                # Opt-in for a dedicated Windows test desktop. Only post
                # messages to this run's GPUI process, never global input.
                Assert-HeronWindow
                $script:scale = [HeronTest.Window]::GetDpiForWindow($hwnd) / 96.0
                $width = [HeronTest.Window]::GetSystemMetrics(0)
                $height = [HeronTest.Window]::GetSystemMetrics(1)
                if ($width -ne 1920 * $scale -or $height -ne 1080 * $scale) {
                    throw 'Fullscreen requires a 1920 x 1080 logical primary display'
                }
                if (-not [HeronTest.Window]::SetWindowPos($hwnd, [IntPtr]::Zero, 0, 0, 0, 0, 0x57)) {
                    throw 'Cannot show the test window'
                }
                Wait-HeronPaint 0 0 $until
                $rect = New-Object HeronTest.Window+Rect
                if (-not [HeronTest.Window]::GetClientRect($hwnd, [ref]$rect)) { throw 'No client area' }
                if ($rect.right -ne $width -or $rect.bottom -ne $height) {
                    Assert-HeronWindow
                    [void][HeronTest.Window]::PostMessage($hwnd, 0x100, 122, 0x00570001)
                    [void][HeronTest.Window]::PostMessage($hwnd, 0x101, 122, 0)
                }
                Wait-HeronPaint $width $height $until
                Write-Host "  fullscreen $width x $height"
            } else {
                Set-HeronClientSize $until -AtEdge
            }
            Start-Sleep -Milliseconds 1400
            return
        }
        Start-Sleep -Milliseconds 150
    } while ((Get-Date) -lt $until)
    throw 'Desktop startup timed out'
}

function Stop-SelectionWindow {
    if ($appProc -and !$appProc.HasExited -and $hwnd -ne [IntPtr]::Zero) {
        Send-HeronMessage 0x10 0 0 0
        if (!$appProc.WaitForExit(10000)) { throw "Window $($appProc.Id) is still open" }
    }
    $script:hwnd = [IntPtr]::Zero
}

# A responsive window can still be waiting for a directory listing or a
# PDF page. Wait for actual ink in the fixed fixture, not an assumed delay.
function Wait-SelectionLayout([string]$Target, [int]$Left, [int]$Top, [int]$Right, [int]$Bottom, [int]$MinInk) {
    $until = (Get-Date).AddSeconds(16)
    do {
        $bitmap = Get-HeronFrame ([int](1920 * $scale)) ([int](1080 * $scale))
        try {
            for ($y = $Top; $y -le $Bottom; $y++) {
                $ink = 0
                for ($x = $Left; $x -le $Right; $x++) {
                    if ($bitmap.GetPixel([int]($x * $scale), [int]($y * $scale)).G -lt 190) { $ink++ }
                    if ($ink -ge $MinInk) { return }
                }
            }
        } finally { $bitmap.Dispose() }
        Start-Sleep -Milliseconds 180
    } while ((Get-Date) -lt $until)
    Save-HeronFrame "failed-$Target"
    throw "Timed out waiting for $Target"
}

function Invoke-PrimaryAction([int]$X, [int]$Top, [int]$Bottom) {
    # Text wrapping affects the y-coordinate. Look only for a filled primary
    # button, not its text, and verify the outcome through MCP and SQLite.
    $until = (Get-Date).AddSeconds(12)
    do {
        $bitmap = Get-HeronFrame ([int](1920 * $scale)) ([int](1080 * $scale))
        $rows = @()
        try {
            for ($y = $Top; $y -lt $Bottom; $y++) {
                $pixels = 0
                for ($dx = -21; $dx -le 21; $dx += 3) {
                    $c = $bitmap.GetPixel([int](($X + $dx) * $scale), [int]($y * $scale))
                    # Primary fill is ACCENT 383A37 or ACCENT_HOVER 20221F.
                    $accent = ([Math]::Abs([int]$c.R - 0x38) -le 3) -and ([Math]::Abs([int]$c.G - 0x3A) -le 3) -and ([Math]::Abs([int]$c.B - 0x37) -le 3)
                    $hover = ([Math]::Abs([int]$c.R - 0x20) -le 3) -and ([Math]::Abs([int]$c.G - 0x22) -le 3) -and ([Math]::Abs([int]$c.B - 0x1F) -le 3)
                    if ($accent -or $hover) { $pixels++ }
                }
                if ($pixels -ge 9) { $rows += $y }
            }
        } finally { $bitmap.Dispose() }
        if ($rows.Count -ge 8 -and ($rows[-1] - $rows[0]) -le 34) {
            Invoke-HeronPointer $X ([int](($rows[0] + $rows[-1]) / 2))
            return
        }
        Start-Sleep -Milliseconds 200
    } while ((Get-Date) -lt $until)
    throw "No unambiguous primary button at $X from $Top to $Bottom"
}

function Assert-SelectionWire([string]$Frame, [bool]$Preview) {
    # This fixed DDPM clip puts the last-step condition and L184 at the same
    # height. Sample only the empty margin between the paper and line gutter.
    $image = [Drawing.Bitmap]::new((Join-Path $run "$Frame.png"))
    try {
        $runs = 0
        $covered = 0
        $on = $false
        for ($x = 768; $x -lt 860; $x++) {
            $ink = $false
            for ($y = 228; $y -le 243; $y++) {
                $c = $image.GetPixel([int]($x * $scale), [int]($y * $scale))
                # Preview ink renders neutral graphite (6a6b69 on white, edges
                # 616361). An accepted wire is either that ink or the older blue.
                $neutral = ($c.R -ge 0x30) -and ($c.R -le 0x87) -and
                    ($c.G -ge $c.R) -and ($c.G -le $c.R + 4) -and
                    ($c.B -ge $c.R - 3) -and ($c.B -le $c.R + 1)
                $blue = ($c.B -gt $c.R + 50) -and ($c.B -gt $c.G + 28)
                if ($neutral -or ($blue -and -not $Preview)) { $ink = $true; break }
            }
            if ($ink) {
                $covered++
                if (-not $on) { $runs++ }
            }
            $on = $ink
        }
        Write-Host "  $Frame margin coverage $covered/92 in $runs runs"
        if ($Preview) {
            if ($runs -lt 5 -or $covered -lt 34 -or $covered -gt 76) {
                throw 'Expected one dashed preview aligned with L184'
            }
        } elseif ($runs -ne 1 -or $covered -lt 89) {
            throw 'Expected a continuous connection after local acceptance'
        }
    } finally { $image.Dispose() }
}

function Invoke-SelectionStep($Step) {
    Write-Host "  $($Step.action)"
    switch ($Step.action) {
        'pair' {
            Invoke-HeronPointer 1580 408
            foreach ($letter in $Step.receipt.ToCharArray()) { Send-HeronMessage 0x102 ([int]$letter) 1 0 }
            Start-Sleep -Milliseconds 500
            Invoke-HeronPointer 1590 444
            Start-Sleep -Milliseconds 550
            Invoke-HeronPointer 1597 364
            Start-Sleep -Milliseconds 900
        }
        'approve' {
            Start-Sleep -Milliseconds 800
            Save-HeronFrame '02-request'
            Invoke-PrimaryAction 1671 430 640
            Start-Sleep -Milliseconds 850
        }
        'dispatch' {
            Save-HeronFrame '02-selection'
            if ($FiveSteps) { Invoke-HeronPointer 1678 504 }
            else { Invoke-HeronPointer 1683 477 }
            Start-Sleep -Milliseconds 850
        }
        'five' {
            Start-Sleep -Milliseconds 1250
            Save-HeronFrame '03-returned'
        }
        'step-preview' {
            # Open the list from the bottom. Unexpanded rows above the
            # selection keep their positions as each item is accepted.
            $n = [int]$Step.number
            Invoke-HeronPointer 1640 (389 + 68 * ($n - 1))
            Start-Sleep -Milliseconds 800
            Save-HeronFrame "04-preview-$n"
        }
        'step-accept' {
            $n = [int]$Step.number
            Invoke-PrimaryAction 1589 410 960
            Start-Sleep -Milliseconds 950
            Save-HeronFrame "05-accepted-$n"
        }
        'finish-steps' {
            Invoke-HeronPointer 1864 210
            Start-Sleep -Milliseconds 700
            Save-HeronFrame '06-finished'
            Invoke-HeronPointer 1650 22
            Start-Sleep -Milliseconds 650
            Invoke-HeronPointer 93 322
            Send-HeronMessage 0x200 0 950 130
            Start-Sleep -Milliseconds 450
            Save-HeronFrame '07-overview'
        }
        'preview' {
            Start-Sleep -Milliseconds 850
            Save-HeronFrame '03-returned'
            Invoke-HeronPointer 1640 342
            Start-Sleep -Milliseconds 850
            Save-HeronFrame '04-preview'
            Assert-SelectionWire '04-preview' $true
        }
        'accept' {
            Invoke-PrimaryAction 1589 420 730
            Start-Sleep -Milliseconds 1000
            Save-HeronFrame '05-accepted'
            Assert-SelectionWire '05-accepted' $false
        }
        'finish' {
            Invoke-HeronPointer 1856 210
            Start-Sleep -Milliseconds 500
            Save-HeronFrame '06-finished'
            Invoke-HeronPointer 1886 157
            Start-Sleep -Milliseconds 600
            Invoke-HeronPointer 1650 22
        }
        'undo' {
            Invoke-HeronPointer 1895 67
            Invoke-HeronPointer 1707 116
            Start-Sleep -Milliseconds 850
            Save-HeronFrame '07-undone'
        }
        'redo' {
            Invoke-HeronPointer 1895 67
            Invoke-HeronPointer 1707 146
            Start-Sleep -Milliseconds 850
            Save-HeronFrame '08-redone'
        }
        'restart' {
            Stop-SelectionWindow
            Start-SelectionWindow
            if ($FiveSteps) { Start-Sleep -Milliseconds 1100 }
            Save-HeronFrame '09-reopened'
            if ($FiveSteps) {
                Invoke-HeronPointer 90 420
                Send-HeronMessage 0x200 0 950 130
                Start-Sleep -Milliseconds 740
                Save-HeronFrame '10-third'
            }
        }
        default { throw 'Unknown desktop action' }
    }
}

$previousDpi = [HeronTest.Window]::SetThreadDpiAwarenessContext([IntPtr](-4))
try {
    Start-SelectionWindow
    if ($FiveSteps) {
        Wait-SelectionLayout 'sampling' 45 310 184 332 10
        Invoke-HeronPointer 93 322
        Start-Sleep -Milliseconds 750
        Save-HeronFrame '01-sampling'
        Invoke-HeronPointer 1650 22
        Start-Sleep -Milliseconds 750
    } else {
        Wait-SelectionLayout 'code-folder' 42 177 65 192 5
        Invoke-HeronPointer 22 184
        Wait-SelectionLayout 'diffusion-folder' 96 209 119 223 5
        Invoke-HeronPointer 23 216
        Wait-SelectionLayout 'diffusion-file' 123 241 161 254 7
        Invoke-HeronPointer 85 248
        Wait-SelectionLayout 'paired-source-title' 1100 60 1257 75 24
        1..3 | ForEach-Object { Invoke-HeronPointer 547 67 }
        Wait-SelectionLayout 'page-four-algorithm' 398 207 584 219 150
        Invoke-HeronPointer 647 205 916 333
        Start-Sleep -Milliseconds 450
        Save-HeronFrame '01-draft'
        Invoke-HeronPointer 900 358
    }
    $start = [Diagnostics.ProcessStartInfo]::new($pythonExe)
    $start.UseShellExecute = $false
    $start.CreateNoWindow = $true
    $start.RedirectStandardInput = $true
    $start.RedirectStandardOutput = $true
    $start.StandardInputEncoding = [Text.UTF8Encoding]::new($false)
    $start.StandardOutputEncoding = [Text.UTF8Encoding]::new($false)
    foreach ($v in @('-I','-u',"$PSScriptRoot/mcp-selection-client.py",$run,$server)) { $start.ArgumentList.Add($v) }
    if ($Client -eq 'codex') { $start.ArgumentList.Add($codexExe) }
    if ($FiveSteps) { $start.ArgumentList.Add('--five-steps') }
    $driver = [Diagnostics.Process]::Start($start)
    while ($true) {
        $read = $driver.StandardOutput.ReadLineAsync()
        if (!$read.Wait(60000)) { throw 'Client timed out' }
        if ($null -eq $read.Result) { break }
        $step = $read.Result | ConvertFrom-Json
        Invoke-SelectionStep $step
        $driver.StandardInput.WriteLine('ok')
    }
    if (!$driver.WaitForExit(15000) -or $driver.ExitCode -ne 0) { throw 'MCP client checks failed' }
    foreach ($relative in $fixtures.Keys) {
        if ((Get-FileHash -LiteralPath (Join-Path $project $relative)).Hash -ne $fixtures[$relative]) {
            throw "Fixture changed - $relative"
        }
    }
    Get-Content -LiteralPath "$run/result.json" -Encoding UTF8
} finally {
    if ($driver) {
        $driver.StandardInput.Close()
        [void]$driver.WaitForExit(10000)
        $driver.Dispose()
    }
    try {
        if ($appProc -and !$appProc.HasExited -and $hwnd -ne [IntPtr]::Zero -and !(Test-Path "$run/result.json")) {
            # The fixture's unsaved selection may be left open on failure.
            Send-HeronMessage 0x100 27 1 0
            Send-HeronMessage 0x101 27 1 0
            Invoke-HeronPointer 1698 67
            Start-Sleep -Milliseconds 400
        }
        Stop-SelectionWindow
    } finally {
        [void][HeronTest.Window]::SetThreadDpiAwarenessContext($previousDpi)
    }
}
