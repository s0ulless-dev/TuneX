# Генератор иконок TuneX (только открытые инструменты, рисуем с нуля).
# Использование:  pwsh -File tools/generate_icons.ps1
# Создаёт 32x32.png, 128x128.png и icon.ico в src-tauri/icons.

Add-Type -AssemblyName System.Drawing

$ErrorActionPreference = 'Stop'
$iconsDir = Join-Path $PSScriptRoot '..\src-tauri\icons'
New-Item -ItemType Directory -Force -Path $iconsDir | Out-Null

function New-TuneXBitmap {
    param([int]$Size)

    $bmp = New-Object System.Drawing.Bitmap($Size, $Size)
    $g = [System.Drawing.Graphics]::FromImage($bmp)
    $g.SmoothingMode = [System.Drawing.Drawing2D.SmoothingMode]::AntiAlias

    # Фон: тёмный квадрат с закруглением (стиль системного дашборда).
    $bg = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255, 18, 22, 32))
    $accent = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255, 56, 208, 180))
    $dim = New-Object System.Drawing.SolidBrush ([System.Drawing.Color]::FromArgb(255, 48, 58, 82))

    $radius = [Math]::Max(4, [int]($Size * 0.22))
    $path = New-Object System.Drawing.Drawing2D.GraphicsPath
    $d = $radius * 2
    $path.AddArc(0, 0, $d, $d, 180, 90)
    $path.AddArc($Size - $d - 1, 0, $d, $d, 270, 90)
    $path.AddArc($Size - $d - 1, $Size - $d - 1, $d, $d, 0, 90)
    $path.AddArc(0, $Size - $d - 1, $d, $d, 90, 90)
    $path.CloseFigure()
    $g.FillPath($bg, $path)

    # Символ «ползунок настройки»: горизонтальные линии с узлами-регуляторами.
    $linePen = New-Object System.Drawing.Pen -ArgumentList ([System.Drawing.Color]::FromArgb(255, 210, 220, 235))
    $linePen.Width = [Math]::Max(1.0, $Size * 0.055)
    $linePen.StartCap = [System.Drawing.Drawing2D.LineCap]::Round
    $linePen.EndCap = [System.Drawing.Drawing2D.LineCap]::Round

    $y1 = $Size * 0.32; $y2 = $Size * 0.68
    $xL = $Size * 0.22; $xR = $Size * 0.78
    $g.DrawLine($linePen, $xL, $y1, $xR, $y1)
    $g.DrawLine($linePen, $xL, $y2, $xR, $y2)

    # Узлы-регуляторы: верхний смещён вправо (усиление), нижний влево.
    $nodeR = $Size * 0.115
    $g.FillEllipse($accent, $Size * 0.62 - $nodeR, $y1 - $nodeR, $nodeR * 2, $nodeR * 2)
    $g.FillEllipse($dim,    $Size * 0.38 - $nodeR, $y2 - $nodeR, $nodeR * 2, $nodeR * 2)
    $g.FillEllipse($accent, $Size * 0.62 - $nodeR * 0.45, $y1 - $nodeR * 0.45, $nodeR * 0.9, $nodeR * 0.9)

    $g.Dispose()
    return $bmp
}

function Save-Png {
    param([int]$Size, [string]$Name)
    $bmp = New-TuneXBitmap -Size $Size
    $target = Join-Path $iconsDir $Name
    $bmp.Save($target, [System.Drawing.Imaging.ImageFormat]::Png)
    $bmp.Dispose()
    Write-Host "OK  $target"
}

function Save-Ico {
    # ICO-контейнер с PNG-записями (поддерживается Windows Vista+).
    param([int[]]$Sizes, [string]$Name)
    $streams = @()
    $entries = @()
    $offset = 6 + 16 * $Sizes.Count
    foreach ($s in $Sizes) {
        $bmp = New-TuneXBitmap -Size $s
        $ms = New-Object System.IO.MemoryStream
        $bmp.Save($ms, [System.Drawing.Imaging.ImageFormat]::Png)
        $bmp.Dispose()
        $bytes = $ms.ToArray()
        $ms.Dispose()
        $entries += [pscustomobject]@{ Size = $s; Data = $bytes; Offset = $offset }
        $offset += $bytes.Length
    }

    $ico = Join-Path $iconsDir $Name
    $fs = [System.IO.File]::Create($ico)
    $bw = New-Object System.IO.BinaryWriter($fs)
    $bw.Write([uint16]0)          # reserved
    $bw.Write([uint16]1)          # type: icon
    $bw.Write([uint16]$Sizes.Count)
    foreach ($e in $entries) {
        $dim = if ($e.Size -ge 256) { 0 } else { $e.Size }
        $bw.Write([byte]$dim)     # width (0 = 256)
        $bw.Write([byte]$dim)     # height
        $bw.Write([byte]0)        # palette
        $bw.Write([byte]0)        # reserved
        $bw.Write([uint16]1)      # planes
        $bw.Write([uint16]32)     # bpp
        $bw.Write([uint32]$e.Data.Length)
        $bw.Write([uint32]$e.Offset)
    }
    foreach ($e in $entries) { $bw.Write($e.Data) }
    $bw.Flush(); $bw.Dispose(); $fs.Dispose()
    Write-Host "OK  $ico"
}

Save-Png -Size 32  -Name '32x32.png'
Save-Png -Size 128 -Name '128x128.png'
Save-Ico -Sizes @(16, 32, 48, 256) -Name 'icon.ico'
