[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][string]$Executable,
    [string]$FixtureDirectory=(Join-Path ([IO.Path]::GetTempPath()) ('Prism-Surface-QA-'+[guid]::NewGuid().ToString('N')))
)
$ErrorActionPreference='Stop'
$exe=Get-Item -LiteralPath ([IO.Path]::GetFullPath($Executable))
if($exe.PSIsContainer -or ($exe.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $exe.Name -notmatch '^prism[- ]player\.exe$') { throw 'Expected a regular Prism Player executable.' }
$fixtures=[string](& (Join-Path $PSScriptRoot 'New-PrismFixtures.ps1') -Directory $FixtureDirectory)
$avi=Join-Path $fixtures 'geometric.avi'
if((Get-FileHash -LiteralPath $avi -Algorithm SHA256).Hash -ne 'A7CBA0EACFBE6EFBC7A512FF5CF7240571B6CF3E7FDE4FEC8EB9595799247AFC') { throw 'Synthetic AVI integrity check failed.' }
if(-not ('PrismSurfaceQa.Native' -as [type])) {
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Runtime.InteropServices;
using System.Text;
namespace PrismSurfaceQa {
    public sealed class Child {
        public IntPtr Handle; public string ClassName; public bool VisibleStyle;
        public int X,Y,Width,Height;
    }
    public static class Native {
        private delegate bool EnumProc(IntPtr h,IntPtr p);
        [StructLayout(LayoutKind.Sequential)] private struct RECT { public int Left,Top,Right,Bottom; }
        [StructLayout(LayoutKind.Sequential)] private struct POINT { public int X,Y; }
        [DllImport("user32.dll")] private static extern bool EnumWindows(EnumProc f,IntPtr p);
        [DllImport("user32.dll")] private static extern bool EnumChildWindows(IntPtr h,EnumProc f,IntPtr p);
        [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr h,out uint pid);
        [DllImport("user32.dll",CharSet=CharSet.Unicode)] private static extern int GetWindowText(IntPtr h,StringBuilder s,int n);
        [DllImport("user32.dll",CharSet=CharSet.Unicode)] private static extern int GetClassName(IntPtr h,StringBuilder s,int n);
        [DllImport("user32.dll")] private static extern bool GetWindowRect(IntPtr h,out RECT r);
        [DllImport("user32.dll")] private static extern bool GetClientRect(IntPtr h,out RECT r);
        [DllImport("user32.dll")] private static extern bool ScreenToClient(IntPtr h,ref POINT p);
        [DllImport("user32.dll")] private static extern IntPtr GetParent(IntPtr h);
        [DllImport("user32.dll")] private static extern int GetWindowLongW(IntPtr h,int index);
        [DllImport("user32.dll")] private static extern bool SetWindowPos(IntPtr h,IntPtr z,int x,int y,int w,int height,uint flags);
        [DllImport("user32.dll")] private static extern bool PostMessage(IntPtr h,uint msg,IntPtr w,IntPtr l);
        [DllImport("user32.dll")] private static extern uint GetDpiForWindow(IntPtr h);
        [DllImport("user32.dll")] private static extern IntPtr SetThreadDpiAwarenessContext(IntPtr context);
        public static IntPtr DpiContext(IntPtr context) { return SetThreadDpiAwarenessContext(context); }
        private static bool Own(IntPtr h,uint pid) { uint actual;GetWindowThreadProcessId(h,out actual);return actual==pid; }
        public static IntPtr Find(uint pid) {
            IntPtr hit=IntPtr.Zero;
            EnumWindows(delegate(IntPtr h,IntPtr p){
                if(!Own(h,pid))return true;
                var cls=new StringBuilder(256);GetClassName(h,cls,cls.Capacity);
                if(cls.ToString()=="PrismNativePlayer"){hit=h;return false;}
                return true;
            },IntPtr.Zero);return hit;
        }
        public static bool Park(IntPtr h,uint pid) {
            // Off-screen, no activation, preserve geometry.
            return Own(h,pid)&&SetWindowPos(h,IntPtr.Zero,-20000,-20000,0,0,0x1|0x4|0x10);
        }
        public static int[] ClientSize(IntPtr h,uint pid) {
            RECT r;if(!Own(h,pid)||!GetClientRect(h,out r))throw new InvalidOperationException("Window ownership/size");
            return new int[]{r.Right-r.Left,r.Bottom-r.Top};
        }
        public static uint Dpi(IntPtr h,uint pid) { if(!Own(h,pid))return 0;return GetDpiForWindow(h); }
        public static bool ResizeClient(IntPtr h,uint pid,int w,int height) {
            RECT r,c;
            if(!Own(h,pid)||!GetWindowRect(h,out r)||!GetClientRect(h,out c))return false;
            // Keep the frame width/height measured for this exact window and DPI.
            return SetWindowPos(h,IntPtr.Zero,0,0,w+(r.Right-r.Left)-(c.Right-c.Left),
                height+(r.Bottom-r.Top)-(c.Bottom-c.Top),0x2|0x4|0x10);
        }
        public static Child[] Children(IntPtr host,uint pid,bool direct) {
            if(!Own(host,pid))throw new InvalidOperationException("Host ownership changed");
            var list=new List<Child>();
            EnumChildWindows(host,delegate(IntPtr h,IntPtr p){
                if(!Own(h,pid)||(direct&&GetParent(h)!=host))return true;
                RECT r;if(!GetWindowRect(h,out r))return true;
                POINT top=new POINT{X=r.Left,Y=r.Top},bottom=new POINT{X=r.Right,Y=r.Bottom};
                if(!ScreenToClient(host,ref top)||!ScreenToClient(host,ref bottom))return true;
                var cls=new StringBuilder(256);GetClassName(h,cls,cls.Capacity);
                list.Add(new Child{Handle=h,ClassName=cls.ToString(),VisibleStyle=(GetWindowLongW(h,-16)&0x10000000)!=0,
                    X=top.X,Y=top.Y,Width=bottom.X-top.X,Height=bottom.Y-top.Y});
                return true;
            },IntPtr.Zero);
            return list.ToArray();
        }
        public static bool Close(IntPtr h,uint pid){return Own(h,pid)&&PostMessage(h,0x10,IntPtr.Zero,IntPtr.Zero);}
    }
}
'@
}
function Test-Shape([string]$label,[int]$width,[int]$height) {
    $oldProfile=[Environment]::GetEnvironmentVariable('PRISM_QA_PROFILE','Process')
    [Environment]::SetEnvironmentVariable('PRISM_QA_PROFILE',$fixtures,'Process')
    try {
        $p=Start-Process -FilePath $exe.FullName -WorkingDirectory $exe.DirectoryName -ArgumentList ('"'+$avi+'"') -WindowStyle Hidden -PassThru
    } finally { [Environment]::SetEnvironmentVariable('PRISM_QA_PROFILE',$oldProfile,'Process') }
    $h=[IntPtr]::Zero;$result=$null
    try {
        $deadline=[DateTime]::UtcNow.AddSeconds(12)
        do {
            if($p.HasExited){throw "Prism exited early in $label (code $($p.ExitCode))."}
            $h=[PrismSurfaceQa.Native]::Find([uint32]$p.Id)
            if($h -eq [IntPtr]::Zero){Start-Sleep -Milliseconds 40}
        } while($h -eq [IntPtr]::Zero -and [DateTime]::UtcNow -lt $deadline)
        if($h -eq [IntPtr]::Zero){throw 'Owned Prism Player HWND missing.'}
        if(-not [PrismSurfaceQa.Native]::Park($h,[uint32]$p.Id)){throw 'Could not park exact test window off-screen.'}
        if($width -gt 0) {
            if(-not [PrismSurfaceQa.Native]::ResizeClient($h,[uint32]$p.Id,$width,$height)){throw 'Native resize failed.'}
        }
        # The four-second original fixture may end; poll the live renderer before playback ends.
        $deadline=[DateTime]::UtcNow.AddMilliseconds(3350)
        $last=$null
        do {
            if($p.HasExited){throw "Prism exited during $label."}
            $size=[PrismSurfaceQa.Native]::ClientSize($h,[uint32]$p.Id)
            $direct=@([PrismSurfaceQa.Native]::Children($h,[uint32]$p.Id,$true))
            $hosts=@($direct|Where-Object {
                $_.ClassName -in @('Static','PrismVideoMatte') -and $_.X -eq 0 -and $_.Y -eq 0 -and $_.Width -eq $size[0] -and
                ($size[1]-$_.Height) -in (1..70) -and $_.VisibleStyle
            })
            $last=[ordered]@{
                ClientWidth=$size[0];ClientHeight=$size[1];DirectChildren=@($direct|Select-Object ClassName,X,Y,Width,Height,VisibleStyle)
            }
            if($hosts.Count -eq 1 -and ($width -eq 0 -or ($size[0] -eq $width -and $size[1] -eq $height))) {
                $hostWindow=$hosts[0]
                $footerControls=@($direct|Where-Object {$_.Handle -ne $hostWindow.Handle})
                $badFooter=@($footerControls|Where-Object {
                    $_.X -lt 0 -or $_.Y -lt ($hostWindow.Y+$hostWindow.Height) -or
                    $_.Width -le 0 -or $_.Height -le 0 -or
                    ($_.X+$_.Width) -gt $size[0] -or ($_.Y+$_.Height) -gt $size[1]
                })
                $overlaps=@()
                for($i=0;$i -lt $footerControls.Count;$i++){
                    $a=$footerControls[$i]
                    if(-not $a.VisibleStyle){continue}
                    for($j=$i+1;$j -lt $footerControls.Count;$j++){
                        $b=$footerControls[$j]
                        if(-not $b.VisibleStyle){continue}
                        if($a.X -lt ($b.X+$b.Width) -and ($a.X+$a.Width) -gt $b.X -and
                            $a.Y -lt ($b.Y+$b.Height) -and ($a.Y+$a.Height) -gt $b.Y){
                            $overlaps+=($a.ClassName+' / '+$b.ClassName)
                        }
                    }
                }
                $last['FooterOutOfBoundsCount']=$badFooter.Count
                $last['FooterOverlapPairs']=$overlaps
                $nested=@([PrismSurfaceQa.Native]::Children($hostWindow.Handle,[uint32]$p.Id,$false)|
                    Where-Object {$_.Width -gt 0 -and $_.Height -gt 0 -and $_.VisibleStyle})
                if(@($nested|Where-Object ClassName -Like 'VLC video output *').Count -gt 0 -and $badFooter.Count -eq 0 -and $overlaps.Count -eq 0) {
                    $result=[ordered]@{
                        Case=$label;ClientWidth=$size[0];ClientHeight=$size[1];Dpi=[PrismSurfaceQa.Native]::Dpi($h,[uint32]$p.Id)
                        VideoHost=$hostWindow|Select-Object ClassName,X,Y,Width,Height,VisibleStyle
                        BottomGap=$size[1]-$hostWindow.Height;OwnedDirectChildCount=$direct.Count
                        FooterControls=@($footerControls|Select-Object ClassName,X,Y,Width,Height,VisibleStyle)
                        FooterOverlapPairs=$overlaps;FooterOutOfBoundsCount=$badFooter.Count
                        ActiveNestedRendererChildren=$nested.Count
                        NestedWindows=@($nested|Select-Object ClassName,X,Y,Width,Height,VisibleStyle)
                    }
                    break
                }
                $last['NestedVisibleCount']=$nested.Count
            }
            Start-Sleep -Milliseconds 40
        } while([DateTime]::UtcNow -lt $deadline)
        if(-not $result){throw "Geometry/renderer assertion failed ($label): $($last|ConvertTo-Json -Depth 4 -Compress)"}
        if(-not [PrismSurfaceQa.Native]::Close($h,[uint32]$p.Id) -or -not $p.WaitForExit(10000)){
            throw 'Test process did not close normally.'
        }
        if($p.ExitCode -ne 0){throw "Prism returned exit $($p.ExitCode)."}
        $result['ExitCode']=$p.ExitCode
        [pscustomobject]$result
    } finally {
        if(-not $p.HasExited) {
            if($h -ne [IntPtr]::Zero){$null=[PrismSurfaceQa.Native]::Close($h,[uint32]$p.Id)}
            if(-not $p.WaitForExit(2000)){
                # Stop only this synthetic QA process created by this invocation.
                $p.Kill(); $null=$p.WaitForExit(5000)
            }
        }
        $p.Dispose()
    }
}
$previousContext=[PrismSurfaceQa.Native]::DpiContext([IntPtr](-4))
try {
    $cases=@(Test-Shape -label 'default' -width 0 -height 0; Test-Shape -label '900x600-client' -width 900 -height 600)
    $out=[ordered]@{
        Executable=$exe.FullName;ExecutableSha256=(Get-FileHash -LiteralPath $exe.FullName -Algorithm SHA256).Hash
        SyntheticFixtureDirectory=$fixtures;Cases=$cases
        Notes='Exactly one owned video host at client origin; all direct footer controls remain inside the footer and visible controls do not overlap; owned renderer descendants verified. No desktop capture, actual user files, or network.'
    }
    $out|ConvertTo-Json -Depth 7|Set-Content -LiteralPath (Join-Path $fixtures 'video-surface-report.json') -Encoding utf8
    $out|ConvertTo-Json -Depth 7
} finally {
    if($previousContext -ne [IntPtr]::Zero){$null=[PrismSurfaceQa.Native]::DpiContext($previousContext)}
}

