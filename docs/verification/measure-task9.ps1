# NetSpeedLite Task 9 性能测量脚本（PowerShell）
# 在 netspeedlite.exe 所在目录执行；运行前确保没有正在运行的实例。
$exe = (Resolve-Path .\netspeedlite.exe).Path
"ExeMB=$([math]::Round((Get-Item $exe).Length/1MB,3))"
$sw = [Diagnostics.Stopwatch]::StartNew()
$p = Start-Process $exe -PassThru
while ($sw.ElapsedMilliseconds -lt 5000) {
    $p.Refresh()
    if ($p.MainWindowHandle -ne 0) { break }
    Start-Sleep -Milliseconds 10
}
$sw.Stop()
"StartupMs=$($sw.ElapsedMilliseconds) MainWindowHandle=$($p.MainWindowHandle)"
# 先静置采样 60 秒 CPU（期间不要操作窗口），内存按设计在静置后测量。
# 本机进程计数器实例需要括号形式，无括号写法会报路径转换错误。
$samples = (Get-Counter '\Process(netspeedlite)\% Processor Time' -SampleInterval 1 -MaxSamples 60).CounterSamples.CookedValue
"CPU60Avg=$([math]::Round(($samples | Measure-Object -Average).Average,3))"
$proc = Get-Process -Id $p.Id
"WorkingSetMB=$([math]::Round($proc.WorkingSet64/1MB,2))"
"PrivateMB=$([math]::Round($proc.PrivateMemorySize64/1MB,2))"
