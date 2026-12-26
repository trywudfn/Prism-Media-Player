[CmdletBinding()]
param([Parameter(Mandatory=$true)][string]$Executable,[switch]$ExpectReleased,[string]$FixtureDirectory=(Join-Path ([IO.Path]::GetTempPath()) ('Prism-Transitions-QA-'+[guid]::NewGuid().ToString('N'))))
$ErrorActionPreference='Stop'
$exe=Get-Item -LiteralPath ([IO.Path]::GetFullPath($Executable))
if($exe.PSIsContainer -or ($exe.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $exe.Name -notmatch '^prism(?:[- ][a-z0-9.]+)+\.exe$'){throw 'Expected regular Prism executable.'}
$fixture=[string](& (Join-Path $PSScriptRoot 'New-PrismAdvancedFixtures.ps1') -Directory $FixtureDirectory)
# Reuse native ownership-checked helper definitions only, not the original test execution.
foreach($pair in @(@('Test-PrismNativeControls.ps1','PrismNativeControlsQa.Win'),@('Test-PrismVisualArtifacts.ps1','PrismVisualQa.Win'))){
 $source=[IO.File]::ReadAllText((Join-Path $PSScriptRoot $pair[0])); $i=$source.IndexOf('using System;'); $j=$source.IndexOf("'@",$i)
 if($i -lt 0 -or $j -le $i){throw 'Native helper unavailable.'}
 Add-Type -TypeDefinition $source.Substring($i,$j-$i)
}
Add-Type -TypeDefinition @'
using System;
using System.Text;
using System.Runtime.InteropServices;
public static class PrismTransitionsQa {
 [DllImport("user32.dll")]private static extern uint GetWindowThreadProcessId(IntPtr h,out uint pid);
 [DllImport("user32.dll",CharSet=CharSet.Unicode)]private static extern int GetWindowText(IntPtr h,StringBuilder s,int n);
 public static string Title(IntPtr h,uint pid){uint actual;GetWindowThreadProcessId(h,out actual);if(h==IntPtr.Zero||pid!=actual)throw new InvalidOperationException("Owner changed");var s=new StringBuilder(512);GetWindowText(h,s,s.Capacity);return s.ToString();}
}
'@
$utf8=[Text.UTF8Encoding]::new($false)
$playlist=Join-Path $fixture 'transitions.m3u'
[IO.File]::WriteAllLines($playlist,@('#EXTM3U','long-silent.wav','long-geometric.avi','silent.wav','geometric.avi'),$utf8)
$profile=Join-Path $fixture 'qa-profile-transitions'
[IO.Directory]::CreateDirectory($profile)|Out-Null
[IO.File]::WriteAllText((Join-Path $profile 'settings.json'),'{"schema":1,"resume_enabled":false,"thumbnails":false,"auto_hide_fullscreen":false}', $utf8)
$old=[Environment]::GetEnvironmentVariable('PRISM_QA_PROFILE','Process')
[Environment]::SetEnvironmentVariable('PRISM_QA_PROFILE',$profile,'Process')
try{$p=Start-Process -FilePath $exe.FullName -WorkingDirectory $exe.DirectoryName -ArgumentList ('"'+$playlist+'"') -WindowStyle Hidden -PassThru}finally{[Environment]::SetEnvironmentVariable('PRISM_QA_PROFILE',$old,'Process')}
$owner=[uint32]$p.Id;$h=[IntPtr]::Zero;$samples=[Collections.Generic.List[object]]::new();$failure=$null
function Wait-For([scriptblock]$Condition,[int]$Milliseconds,[string]$Failure) {
 $end=[DateTime]::UtcNow.AddMilliseconds($Milliseconds)
 do{if($p.HasExited){throw "Player exited unexpectedly: $($p.ExitCode)"};if(& $Condition){return};Start-Sleep -Milliseconds 45}while([DateTime]::UtcNow -lt $end)
 throw $Failure
}
function C([int]$id){[PrismNativeControlsQa.Win]::Child($h,$owner,$id)}
function Enabled([int]$id){[PrismNativeControlsQa.Win]::Enabled($h,(C $id),$owner)}
function Label([int]$id){[PrismNativeControlsQa.Win]::Text($h,(C $id),$owner)}
function Pos([int]$id){[PrismNativeControlsQa.Win]::TrackPos($h,(C $id),$owner)}
function Click([int]$id){[PrismNativeControlsQa.Win]::Click($h,(C $id),$owner)}
function SetPos([int]$id,[int]$pos){[PrismNativeControlsQa.Win]::SetPositionAndNotify($h,(C $id),$owner,$pos)}
function Title{[PrismTransitionsQa]::Title($h,$owner)}
function Active([string]$file){(Title).EndsWith($file) -and (Label 103) -eq 'Pause' -and (Enabled 201) -and (Pos 201) -gt 30}
function Sample([string]$phase){
 $p.Refresh(); $samples.Add([pscustomobject]@{Phase=$phase;Title=(Title);Play=(Label 103);Stop=(Enabled 104);Previous=(Enabled 102);Next=(Enabled 105);Seek=(Enabled 201);Position=(Pos 201);Volume=(Pos 202);Mute=(Label 106);WorkingMiB=[Math]::Round($p.WorkingSet64/1MB,2);PrivateMiB=[Math]::Round($p.PrivateMemorySize64/1MB,2);Gdi=[PrismNativeControlsQa.Win]::GdiObjects($p.Handle);Threads=$p.Threads.Count;CpuSeconds=$p.TotalProcessorTime.TotalSeconds})
}
try{
 Wait-For { $script:h=[PrismNativeControlsQa.Win]::Find($owner); $h -ne [IntPtr]::Zero } 12000 'Owned window missing'
 if(-not [PrismNativeControlsQa.Win]::Park($h,$owner)){throw 'Could not park owned window.'}
 Wait-For {try{Active 'long-silent.wav'}catch{$false}} 8000 'First playlist WAV did not play.'
 Sample 'first-playing'
 if((Enabled 102) -or -not (Enabled 105)){throw 'First playlist boundary controls wrong.'}
 Click 103; Wait-For {(Label 103) -eq 'Play'} 2500 'Pause failed'
 SetPos 201 4800; Wait-For {[Math]::Abs((Pos 201)-4800) -lt 450} 2500 'Paused seek failure'
 Start-Sleep -Milliseconds 350;$a=Pos 201; Start-Sleep -Milliseconds 500;$b=Pos 201
 if([Math]::Abs($a-$b) -gt 120){throw 'Paused timeline moved.'}
 Sample 'paused-seek'
 SetPos 202 33;Click 106; Wait-For {(Label 106) -eq 'Unmute'} 2000 'Mute failed'
 Click 105; Wait-For {Active 'long-geometric.avi'} 8000 'Next audio to video failed.'
 Sample 'next-video'
 if((Pos 202) -ne 33 -or (Label 106) -ne 'Unmute'){throw 'Volume/mute lost across media.'}
 Click 102; Wait-For {Active 'long-silent.wav'} 8000 'Previous video to audio failed.'
 Sample 'previous-audio'
 Click 104;Wait-For {(-not (Enabled 104)) -and (-not (Enabled 201)) -and (Label 103) -eq 'Play'} 2500 'Stop did not disable active controls.'
 Sample 'stopped'
 Click 103;Wait-For {Active 'long-silent.wav'} 8000 'Restart after Stop failed.'
 Sample 'restart'
 # Seek near end to exercise real autoplay transitions, then let last two
 # short files finish naturally. No app-private command dispatch.
 SetPos 201 9600;Wait-For {Active 'long-geometric.avi'} 10000 'Autoplay audio to video failed.'
 Sample 'autoplay-video'
 SetPos 201 9600;Wait-For {Active 'silent.wav'} 12000 'Autoplay video to audio failed.'
 Sample 'autoplay-short-audio'
 Wait-For {Active 'geometric.avi'} 10000 'Natural audio completion did not advance.'
 Sample 'last-playing'
 if((Enabled 105) -or -not (Enabled 102)){throw 'Last playlist boundary controls wrong.'}
 Wait-For {(-not (Enabled 104)) -and (-not (Enabled 201)) -and (Label 103) -eq 'Play'} 10000 'Natural final completion did not stop.'
 Sample 'last-ended'
 Start-Sleep -Seconds 4;Sample 'last-ended-idle-start';Start-Sleep -Seconds 4;Sample 'last-ended-idle-end'
 Click 103;Wait-For {Active 'geometric.avi'} 8000 'Replay after natural end failed.'
 Click 104;Wait-For {(-not (Enabled 104)) -and (-not (Enabled 201))} 2500 'Stop after replay failed.'
 Sample 'replay-stopped'
 # Repeated owned-control cycles exercise resource release, decoder switches.
 for($i=0;$i -lt 4;$i++){
  Click 102;Wait-For {Active 'silent.wav'} 8000 "Cycle $i video to audio failed"
  Click 105;Wait-For {Active 'geometric.avi'} 8000 "Cycle $i audio to video failed"
  Click 104;Wait-For {(-not (Enabled 104)) -and (-not (Enabled 201))} 2500 "Cycle $i stop failed"
  Start-Sleep -Milliseconds 300;Sample "cycle-$i-stopped"
 }
 Start-Sleep -Seconds 2;Sample 'idle-start';Start-Sleep -Seconds 4;Sample 'idle-end'
 if($ExpectReleased){$ended=$samples|Where-Object Phase -eq 'last-ended-idle-end';$idle=$samples|Where-Object Phase -eq 'idle-end';if($ended.Gdi -gt ($idle.Gdi+2) -or $ended.Threads -gt ($idle.Threads+5) -or $ended.PrivateMiB -gt [Math]::Max(45,$idle.PrivateMiB+25)){throw 'Terminal natural EOF retained decoder resources versus explicit Stop.'}}
}catch{$failure=$_.Exception.Message;try{Sample 'failure'}catch{}}
finally{
 if(-not $p.HasExited){if($h -ne [IntPtr]::Zero){[PrismNativeControlsQa.Win]::Close($h,$owner)|Out-Null}; if(-not $p.WaitForExit(6000)){Stop-Process -Id $p.Id -Force;$failure="$failure; owned test window close timed out."}}
 $p.Refresh()
 $report=[pscustomobject]@{Executable=$exe.FullName;Sha256=(Get-FileHash -LiteralPath $exe.FullName).Hash;Fixture=$fixture;Failure=$failure;ExitCode=$p.ExitCode;Samples=$samples.ToArray()}
 $path=Join-Path $fixture 'transitions-report.json'
 [IO.File]::WriteAllText($path,($report|ConvertTo-Json -Depth 6),$utf8)
 Write-Output $path; $report|ConvertTo-Json -Depth 6
}
if($failure){throw $failure}
