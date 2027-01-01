#requires -Version 7.2
<#
.SYNOPSIS
    @brief 435번 순서에 따라 직접 조작한 두 창의 관찰과 위치를 격리 폴더에 남긴다.
.PARAMETER Executable
    @param Executable 검수할 Windows GPUI 실행 파일.
.PARAMETER ProjectPath
    @param ProjectPath 저장 개정과 state.json이 있는 원본 프로젝트.
.PARAMETER OutputDirectory
    @param OutputDirectory 새 검수 폴더를 둘 프로젝트 밖의 위치.
.PARAMETER Preflight
    @param Preflight 원문·경로와 검수 계획만 확인한다. 파일을 쓰거나 앱을 열지 않는다.
.PARAMETER Narrator
    @param Narrator 사용자가 직접 내레이터를 켜고 청취하는 단계를 포함한다.
#>
param(
    [Parameter(Mandatory)] [string] $Executable,
    [Parameter(Mandatory)] [string] $ProjectPath,
    [Parameter(Mandatory)] [string] $OutputDirectory,
    [switch] $Preflight,
    [switch] $Narrator
)
$ErrorActionPreference = 'Stop'

# @brief 연결 지점을 따라가지 않고 상대 경로와 파일별 SHA-256을 한 번 더 해시한다.
function Get-ProjectFingerprint([string] $Root)
{
    $entries = foreach ($item in Get-ChildItem -LiteralPath $Root -Force -Recurse | Sort-Object FullName)
    {
        if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint)
        {
            throw "연결 경로는 제외하십시오. $item"
        }
        if (!$item.PSIsContainer)
        {
            (Get-FileHash -LiteralPath $item.FullName).Hash + ' ' + [IO.Path]::GetRelativePath($Root, $item.FullName)
        }
    }
    $bytes = [Text.Encoding]::UTF8.GetBytes(($entries -join [char]10))
    [Convert]::ToHexString([Security.Cryptography.SHA256]::HashData($bytes))
}

# @brief 모든 단계를 미진행으로 준비해 중단해도 남은 실기 범위를 구별한다.
function New-Observation([string] $Step, [string] $Window, [string] $Guide)
{
    [ordered]@{ step=$Step; window=$Window; guide=$Guide; status='미진행'; note=''; reason=''; windows=@() }
}

$steps = @(
    foreach ($target in '본창', '분리 창')
    {
        New-Observation '1' $target '분리 메모가 필요하면 여세요. 실제 자판으로 창마다 다른 한글 두 글자를 조합·확정하고 표시, 삽입 위치와 반대 창 값 유지를 확인하세요.'
    }
    foreach ($target in '본창', '분리 창')
    {
        New-Observation '2a' $target '조합 중 Backspace와 Esc를 각각 시험하고 입력기가 처리한 방식과 남은 글자를 확인하세요.'
        New-Observation '2b' $target '앞🙂나뒤에서 🙂나를 오른쪽부터 역선택하세요. 조합 취소와 확정을 따로 시험하고 원문, 선택 방향·범위, 중복과 유실을 확인하세요.'
    }
    foreach ($target in '본창', '분리 창')
    {
        $guide = '한자 후보를 열고 첫 항목을 선택하세요. 캐럿과 후보 위치·잘림, 화면과 확정 결과를 확인하고 창을 그대로 두세요.'
        New-Observation '3a' $target "출발 화면에서 $guide"
        New-Observation '3b' $target "배율이 다른 화면으로 옮긴 뒤 $guide"
        New-Observation '3c' $target "출발 화면으로 복귀한 뒤 $guide"
    }
    New-Observation '4a' '분리 창' '내레이터를 직접 켜세요. 본창과 분리 창에서 메모와 단추를 Tab·Shift+Tab으로 왕복하고 들린 이름·역할·값·순서를 확인하세요.'
    New-Observation '4b' '본창' '분리 메모 닫기 단추로 닫고 작업 메모로 돌아온 초점과 실제 안내 음성을 확인하세요.'
    New-Observation '4c' '본창' '분리 창을 다시 열어 Alt+F4로 닫고 작업 메모로 돌아온 초점과 실제 안내 음성을 확인하세요.'
    New-Observation '5' '분리 창' '분리 창이 열려 있으면 닫고 다시 열어 두 메모를 비교하세요. 내레이터·입력기·배율·대비를 원래대로 두고 차이를 적으세요.'
)

$exe = (Get-Item -LiteralPath $Executable).FullName
$source = (Get-Item -LiteralPath $ProjectPath -Force).FullName
$base = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($OutputDirectory)
if (!$IsWindows -or !(Test-Path -LiteralPath $exe -PathType Leaf) -or [IO.Path]::GetExtension($exe) -ne '.exe')
{
    throw 'Windows와 검수할 GPUI 실행 파일이 필요합니다.'
}
foreach ($path in $source, $base)
{
    for ($dir = [IO.DirectoryInfo]::new($path); $dir; $dir = $dir.Parent)
    {
        if ((Test-Path -LiteralPath $dir.FullName) -and (!$dir.Exists -or ($dir.Attributes -band [IO.FileAttributes]::ReparsePoint)))
        {
            throw "일반 폴더를 지정하십시오. $dir"
        }
    }
}
if (($base + '\').StartsWith(($source.TrimEnd('\') + '\'), [StringComparison]::OrdinalIgnoreCase))
{
    throw '출력 폴더는 원본 프로젝트 밖에 두십시오.'
}
$statePath = (Get-Item -LiteralPath "$source\state.json").FullName
$before = Get-ProjectFingerprint $source
$state = Get-Content -Raw -LiteralPath $statePath -Encoding utf8 | ConvertFrom-Json -AsHashtable
$saved = [guid]::Parse($state.saved).ToString()
$sha = (Get-FileHash -LiteralPath "$source\revisions\$saved\project.json").Hash
if ($sha -ne $state.revisions[$saved].sha256)
{
    throw '저장 개정 원문과 등록 해시가 다릅니다.'
}
$report = [ordered]@{
    started=[DateTimeOffset]::Now; windowsBuild=[Environment]::OSVersion.Version.ToString()
    executable=$exe; exeSha=(Get-FileHash -LiteralPath $exe).Hash; project=$source
    stateSha=(Get-FileHash -LiteralPath $statePath).Hash
    saved=$saved; head=$state.head; savedSha=$sha; originalSha=$before; narrator=$Narrator.IsPresent; steps=$steps
}
if ($Preflight)
{
    return $report
}
if ([Console]::IsInputRedirected)
{
    throw '직접 관찰을 입력할 수 있는 Windows 콘솔에서 실행하십시오.'
}

# @brief DWM으로 두 창의 물리 픽셀 좌표, 모니터와 DPI만 읽는다.
if (!('StudioManualWindows' -as [type]))
{
    Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
public static class StudioManualWindows
{
    private delegate bool Visitor(IntPtr window, IntPtr data);
    [DllImport("user32")] private static extern bool EnumWindows(Visitor callback, IntPtr data);
    [DllImport("user32")] private static extern uint GetWindowThreadProcessId(IntPtr window, out uint pid);
    [DllImport("user32")] private static extern bool IsWindowVisible(IntPtr window);
    [DllImport("user32")] private static extern bool IsIconic(IntPtr window);
    [DllImport("user32", CharSet=CharSet.Unicode)] private static extern int GetWindowText(IntPtr window, StringBuilder title, int count);
    [DllImport("user32")] private static extern uint GetDpiForWindow(IntPtr window);
    [DllImport("user32")] private static extern IntPtr MonitorFromWindow(IntPtr window, uint flags);
    [DllImport("dwmapi")] private static extern int DwmGetWindowAttribute(IntPtr window, int key, [Out] int[] rect, int size);
    /// @brief 숨긴 창과 최소화한 창도 남긴다. 표시 영역은 왼쪽, 위, 오른쪽, 아래 순서다.
    public static object[] Read(uint pid)
    {
        var windows = new List<object>();
        bool complete = EnumWindows((w, data) =>
        {
            GetWindowThreadProcessId(w, out uint owner);
            if (owner != pid)
            {
                return true;
            }
            var text = new StringBuilder(80);
            GetWindowText(w, text, text.Capacity);
            string name = text.ToString() == "TraceWave Studio" ? "본창" :
                text.ToString() == "TraceWave Studio · 분리 메모" ? "분리 창" : null;
            if (name != null)
            {
                bool visible = IsWindowVisible(w), minimized = IsIconic(w);
                var bounds = new int[4];
                bool positioned = visible && !minimized && DwmGetWindowAttribute(w, 9, bounds, 16) == 0
                    && bounds[2] > bounds[0] && bounds[3] > bounds[1];
                windows.Add(new { name, hwnd = w.ToInt64(), visible, minimized, rect = positioned ? bounds : null,
                    dpi = GetDpiForWindow(w), screen = MonitorFromWindow(w, 0).ToInt64() });
            }
            return true;
        }, IntPtr.Zero);
        return complete ? windows.ToArray() : Array.Empty<object>();
    }
}
'@
}

# @brief 사용자가 적은 관찰만 보존한다. 화면, 키 입력과 음성은 수집하지 않는다.
function Write-ManualReport
{
    [IO.File]::WriteAllText("$journal.tmp", ($report | ConvertTo-Json -Depth 8))
    [IO.File]::Move("$journal.tmp", $journal, $true)
}

$run = Join-Path $base ('manual-' + [guid]::NewGuid().ToString('N'))
$copy = Join-Path "$run\프로젝트" ([IO.DirectoryInfo]::new($source).Name)
$settings = "$run\앱 상태"
$journal = "$run\observations.json"
$null = New-Item -ItemType Directory -Path "$run\프로젝트", $settings, "$run\임시"
Copy-Item -LiteralPath $source -Destination $copy -Recurse -Force
if ((Get-ProjectFingerprint $copy) -cne $before)
{
    throw '독립 사본이 원문과 다릅니다.'
}
Add-Type -AssemblyName System.Windows.Forms
$report.screens = [Windows.Forms.Screen]::AllScreens.Count
$report.profile = '새 앱 상태 폴더 · 앱 기본 배율'
$report.contrastBefore = [Windows.Forms.SystemInformation]::HighContrast
Write-Host "직접 관찰 기록 · $journal"
Write-Host '검수용 문자열만 사용하세요. 실제 입력과 청취는 직접 하며 각 조작을 마친 뒤 콘솔로 돌아옵니다.'
$report.settings = Read-Host 'Microsoft IME 버전·자판, 화면별 배율과 대비 설정'
$start = [Diagnostics.ProcessStartInfo]::new($exe)
$start.UseShellExecute = $false
$start.WindowStyle = [Diagnostics.ProcessWindowStyle]::Normal
$start.WorkingDirectory = $run
$start.ArgumentList.Add($copy)
$start.Environment['TRACEWAVE_STUDIO_STATE_DIR'] = $settings
$start.Environment['TEMP'] = "$run\임시"
$start.Environment['TMP'] = "$run\임시"
$null = $start.Environment.Remove('TRACEWAVE_CATALOG')
$app = [Diagnostics.Process]::Start($start)
try
{
    $report.processId = $app.Id
    Write-ManualReport
    $origins = @{}
    $moved = @{}
    foreach ($row in $steps)
    {
        if ($app.HasExited)
        {
            break
        }
        if ($row.step -like '4*' -and !$Narrator)
        {
            $row.reason = '청취 선택 안 함'
            continue
        }
        if ($row.step -in '3b', '3c' -and $report.screens -lt 2)
        {
            $row.status = '보류'
            $row.reason = '서로 다른 배율의 화면 두 대 필요'
            continue
        }
        Write-Host "`n$($row.step) · $($row.window) · $($row.guide)"
        $text = Read-Host '관찰 결과를 적으세요. 빈칸은 미진행, ?와 사유는 보류'
        if ([string]::IsNullOrWhiteSpace($text))
        {
            continue
        }
        $row.at = [DateTimeOffset]::Now
        $row.note = $text
        $row.windows = $app.HasExited ? @() : [StudioManualWindows]::Read($app.Id)
        $target = $row.window
        $origin = $origins[$target]
        $current = $row.windows | Where-Object name -CEQ $target
        if ($text.StartsWith('?'))
        {
            $row.reason = $text.Substring(1).Trim() ? $text.Substring(1).Trim() : '관찰자 보류'
        }
        elseif (!$current -or @($current).Count -ne 1 -or !$current.hwnd -or !$current.visible -or
            $current.minimized -or !$current.rect -or !$current.dpi -or !$current.screen)
        {
            $row.reason = '대상 창 또는 화면 정보 미확인'
        }
        elseif ($row.step -eq '3a')
        {
            $origins[$target] = $current
        }
        elseif ($row.step -eq '3b')
        {
            $moved[$target] = $origin -and $current.hwnd -eq $origin.hwnd -and
                $current.screen -ne $origin.screen -and $current.dpi -ne $origin.dpi
            $row.reason = $moved[$target] ? '' : '같은 창의 다른 화면과 배율 이동 미확인'
        }
        elseif ($row.step -eq '3c' -and (!$moved[$target] -or $current.hwnd -ne $origin.hwnd -or
            $current.screen -ne $origin.screen -or $current.dpi -ne $origin.dpi))
        {
            $row.reason = '출발 화면과 배율 복귀 미확인'
        }
        elseif ($row.step -in '4b', '4c' -and $row.windows.name -contains '분리 창')
        {
            $row.reason = '분리 창 닫힘 미확인'
        }
        $row.status = $row.reason ? '보류' : '관찰'
        Write-ManualReport
    }
    Write-Host '검수용 분리 창과 본창을 직접 닫으세요.'
    $app.WaitForExit()
    $report.exitCode = $app.ExitCode
}
finally
{
    $app.Dispose()
    $report.ended = [DateTimeOffset]::Now
    $report.contrastAfter = [Windows.Forms.SystemInformation]::HighContrast
    Write-ManualReport
    $report.exeUnchanged = (Get-FileHash -LiteralPath $exe).Hash -ceq $report.exeSha
    $report.sourceUnchanged = (Get-ProjectFingerprint $source) -ceq $before
    $report.copyUnchanged = (Get-ProjectFingerprint $copy) -ceq $before
    Write-ManualReport
    Write-Host "관찰 항목과 보류 사유를 검토하세요. $journal"
}
