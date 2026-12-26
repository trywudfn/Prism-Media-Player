[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][string]$Executable,
    [string]$FixtureDirectory=(Join-Path ([IO.Path]::GetTempPath()) ('Prism-Advanced-QA-'+[guid]::NewGuid().ToString('N')))
)
$ErrorActionPreference='Stop'
$exe=Get-Item -LiteralPath ([IO.Path]::GetFullPath($Executable))
if($exe.PSIsContainer -or ($exe.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $exe.Name -notmatch '^prism[- ]player\.exe$'){throw 'Expected regular Prism Player executable.'}
$exeHash=(Get-FileHash -LiteralPath $exe.FullName).Hash
$fixtures=[string](& (Join-Path $PSScriptRoot 'New-PrismAdvancedFixtures.ps1') -Directory $FixtureDirectory -IncludeMusicFixtures)
$video=Join-Path $fixtures 'long-geometric.avi';$audio=Join-Path $fixtures 'long-silent.wav'
if((Get-FileHash -LiteralPath $video).Hash -ne '31836C63FFA987EDCB64613B843EE3E17D7D89921A6A07767DA9D3CF102B7E40' -or
   (Get-FileHash -LiteralPath $audio).Hash -ne '2863C6EE37B51CA4509EB8A7938138890AB14AADE27C0CBB81B9CD9C9661596A'){throw 'Long synthetic fixture hashes differ.'}
if(-not(Test-Path -LiteralPath (Join-Path $fixtures '.prism-synthetic-fixtures')) -or -not(Test-Path -LiteralPath (Join-Path $fixtures '.prism-advanced-fixtures'))){throw 'Fresh fixture markers missing.'}
# Only this isolated synthetic profile will be written, never the default profile.
$profile=Join-Path $fixtures 'qa-profile-native'
$null=New-Item -ItemType Directory -Path $profile
$settings=Join-Path $profile 'settings.json'
# Valid documented data-only custom single-key bindings avoid sending global
# modifier or mouse input. The test drives the same native keyboard handler.
$entries=@(
    @('open',79,1),@('add',79,3),@('playlist',76,1),@('settings',121,2),
    @('play_pause',32,0),@('stop',83,0),@('prev',80,0),@('next',78,0),
    @('seek_back',37,0),@('seek_forward',39,0),@('volume_up',38,0),@('volume_down',40,0),
    @('mute',77,0),@('fullscreen',122,0),@('frame_step',115,0),
    @('loop_start',116,0),@('loop_end',117,0),@('clear_loop',118,0),
    @('mini_player',112,0),@('picture_in_picture',113,0),@('always_on_top',114,0)
)
$bindings=@($entries|ForEach-Object {[ordered]@{action=$_[0];key=[int]$_[1];modifiers=[int]$_[2]}})
$config=[ordered]@{
    schema=1;light_theme=$true;accent=(220 -bor (80 -shl 8) -bor (120 -shl 16))
    resume_enabled=$true;thumbnails=$true;auto_hide_fullscreen=$true;always_on_top=$false
    shortcuts=[ordered]@{entries=$bindings};resume=@()
}
$config|ConvertTo-Json -Depth 6|Set-Content -LiteralPath $settings -Encoding utf8
$initialSettingsHash=(Get-FileHash -LiteralPath $settings).Hash
if(-not ('PrismAdvancedQa.Win' -as [type])){
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Text;
using System.Runtime.InteropServices;
namespace PrismAdvancedQa {
    public sealed class Child {
        public IntPtr Handle;public int Id;public string ClassName;public int X,Y,Width,Height;public bool VisibleStyle;
    }
    public static class Win {
        private delegate bool EnumProc(IntPtr h,IntPtr p);
        [StructLayout(LayoutKind.Sequential)]private struct RECT{public int Left,Top,Right,Bottom;}
        [StructLayout(LayoutKind.Sequential)]private struct POINT{public int X,Y;}
        [StructLayout(LayoutKind.Sequential)]private struct BMI{
            public uint Size;public int Width,Height;public ushort Planes,BitCount;public uint Compression,SizeImage;public int XPels,YPels;public uint Used,Important;
        }
        [DllImport("user32.dll")]private static extern bool EnumWindows(EnumProc f,IntPtr p);
        [DllImport("user32.dll")]private static extern bool EnumChildWindows(IntPtr h,EnumProc f,IntPtr p);
        [DllImport("user32.dll")]private static extern uint GetWindowThreadProcessId(IntPtr h,out uint pid);
        [DllImport("user32.dll",CharSet=CharSet.Unicode)]private static extern int GetClassName(IntPtr h,StringBuilder s,int n);
        [DllImport("user32.dll",CharSet=CharSet.Unicode)]private static extern IntPtr GetPropW(IntPtr h,string name);
        [DllImport("user32.dll")]private static extern IntPtr GetDlgItem(IntPtr h,int id);
        [DllImport("user32.dll")]private static extern int GetDlgCtrlID(IntPtr h);
        [DllImport("user32.dll")]private static extern IntPtr GetParent(IntPtr h);
        [DllImport("user32.dll")]private static extern int GetWindowLongW(IntPtr h,int i);
        [DllImport("user32.dll")]private static extern bool GetWindowRect(IntPtr h,out RECT r);
        [DllImport("user32.dll")]private static extern bool GetClientRect(IntPtr h,out RECT r);
        [DllImport("user32.dll")]private static extern bool ScreenToClient(IntPtr h,ref POINT p);
        [DllImport("user32.dll")]private static extern bool SetWindowPos(IntPtr h,IntPtr z,int x,int y,int w,int ht,uint flags);
        [DllImport("user32.dll")]private static extern bool IsWindowEnabled(IntPtr h);
        [DllImport("user32.dll")]private static extern bool PostMessage(IntPtr h,uint msg,IntPtr w,IntPtr l);
        [DllImport("user32.dll",EntryPoint="SendMessageTimeoutW")]private static extern IntPtr SendMsg(IntPtr h,uint msg,UIntPtr w,IntPtr l,uint flags,uint timeout,out UIntPtr result);
        [DllImport("user32.dll",EntryPoint="SendMessageTimeoutW",CharSet=CharSet.Unicode)]private static extern IntPtr SendText(IntPtr h,uint msg,UIntPtr w,StringBuilder l,uint flags,uint timeout,out UIntPtr result);
        [DllImport("user32.dll")]private static extern IntPtr GetDC(IntPtr h);
        [DllImport("user32.dll")]private static extern int ReleaseDC(IntPtr h,IntPtr dc);
        [DllImport("user32.dll")]private static extern bool PrintWindow(IntPtr h,IntPtr dc,uint flags);
        [DllImport("gdi32.dll")]private static extern IntPtr CreateCompatibleDC(IntPtr dc);
        [DllImport("gdi32.dll")]private static extern IntPtr CreateCompatibleBitmap(IntPtr dc,int w,int h);
        [DllImport("gdi32.dll")]private static extern IntPtr SelectObject(IntPtr dc,IntPtr o);
        [DllImport("gdi32.dll")]private static extern bool DeleteObject(IntPtr o);
        [DllImport("gdi32.dll")]private static extern bool DeleteDC(IntPtr dc);
        [DllImport("gdi32.dll")]private static extern int GetDIBits(IntPtr dc,IntPtr bmp,uint start,uint lines,[Out] byte[] bits,ref BMI bmi,uint usage);
        public static bool Own(IntPtr h,uint pid){uint actual;GetWindowThreadProcessId(h,out actual);return h!=IntPtr.Zero&&actual==pid;}
        private static void Guard(IntPtr h,uint pid){if(!Own(h,pid))throw new InvalidOperationException("HWND ownership changed");}
        private static void GuardChild(IntPtr h,IntPtr child,uint pid){Guard(h,pid);Guard(child,pid);if(GetParent(child)!=h)throw new InvalidOperationException("Child not owned by exact parent");}
        private static string ClassName(IntPtr h){var s=new StringBuilder(256);GetClassName(h,s,s.Capacity);return s.ToString();}
        public static IntPtr Find(uint pid){IntPtr hit=IntPtr.Zero;EnumWindows(delegate(IntPtr h,IntPtr p){if(Own(h,pid)&&ClassName(h)=="PrismNativePlayer"){hit=h;return false;}return true;},IntPtr.Zero);return hit;}
        public static IntPtr ChildWindow(IntPtr h,uint pid,int id){Guard(h,pid);IntPtr c=GetDlgItem(h,id);GuardChild(h,c,pid);return c;}
        public static bool Enabled(IntPtr h,IntPtr c,uint pid){GuardChild(h,c,pid);return IsWindowEnabled(c);}
        public static string Text(IntPtr h,IntPtr c,uint pid){
            GuardChild(h,c,pid);var s=new StringBuilder(512);UIntPtr result;if(SendText(c,0xd,(UIntPtr)s.Capacity,s,2,2000,out result)==IntPtr.Zero)throw new InvalidOperationException("Text query timeout");return s.ToString();
        }
        private static long Send(IntPtr h,uint msg,ulong w,long l){UIntPtr r;if(SendMsg(h,msg,(UIntPtr)w,new IntPtr(l),2,2000,out r)==IntPtr.Zero)throw new InvalidOperationException("Owned window message timeout");return unchecked((long)r.ToUInt64());}
        public static int Pos(IntPtr h,IntPtr c,uint pid){GuardChild(h,c,pid);return (int)Send(c,0x400,0,0);}
        public static void Seek(IntPtr h,IntPtr c,uint pid,int pos){
            GuardChild(h,c,pid);if(!IsWindowEnabled(c)||pos<0||pos>10000)throw new InvalidOperationException("Invalid test seek");
            Send(c,0x405,1,pos);Send(h,0x114,((ulong)pos<<16)|5u,c.ToInt64());Send(h,0x114,((ulong)pos<<16)|4u,c.ToInt64());Send(h,0x114,8,c.ToInt64());
        }
        public static void Key(IntPtr h,uint pid,uint vk){Guard(h,pid);Send(h,0x100,vk,1);Send(h,0x101,vk,unchecked((int)0xc0000001));}
        public static bool Park(IntPtr h,uint pid){Guard(h,pid);return SetWindowPos(h,IntPtr.Zero,-20000,-20000,0,0,1|4|16);}
        public static int[] Bounds(IntPtr h,uint pid){Guard(h,pid);RECT r;if(!GetWindowRect(h,out r))throw new InvalidOperationException("Bounds");return new int[]{r.Left,r.Top,r.Right-r.Left,r.Bottom-r.Top};}
        public static int[] ClientSize(IntPtr h,uint pid){Guard(h,pid);RECT r;if(!GetClientRect(h,out r))throw new InvalidOperationException("Client bounds");return new int[]{r.Right-r.Left,r.Bottom-r.Top};}
        public static bool Topmost(IntPtr h,uint pid){Guard(h,pid);return (GetWindowLongW(h,-20)&8)!=0;}
        public static bool Popup(IntPtr h,uint pid){Guard(h,pid);return (unchecked((uint)GetWindowLongW(h,-16))&0x80000000u)!=0;}
        public static int Mode(IntPtr h,uint pid){Guard(h,pid);return (int)GetPropW(h,"PrismWindowMode").ToInt64();}
        public static Child[] Children(IntPtr host,uint pid,bool direct){
            Guard(host,pid);var a=new List<Child>();
            EnumChildWindows(host,delegate(IntPtr h,IntPtr p){
                if(!Own(h,pid)||(direct&&GetParent(h)!=host))return true;
                RECT r;if(!GetWindowRect(h,out r))return true;
                POINT top=new POINT{X=r.Left,Y=r.Top},bottom=new POINT{X=r.Right,Y=r.Bottom};
                if(!ScreenToClient(host,ref top)||!ScreenToClient(host,ref bottom))return true;
                a.Add(new Child{Handle=h,Id=GetDlgCtrlID(h),ClassName=ClassName(h),X=top.X,Y=top.Y,Width=bottom.X-top.X,Height=bottom.Y-top.Y,VisibleStyle=(GetWindowLongW(h,-16)&0x10000000)!=0});return true;
            },IntPtr.Zero);return a.ToArray();
        }
        public static bool Close(IntPtr h,uint pid){return Own(h,pid)&&PostMessage(h,0x10,IntPtr.Zero,IntPtr.Zero);}
        // Request rendering of this exact owned test HWND only. No desktop DC,
        // screen capture, cursor movement, or other application access.
        public static int[] SampleTheme(IntPtr h,uint pid,int r,int g,int b){
            int[] size=ClientSize(h,pid);int w=size[0],ht=size[1];
            if(w<1||ht<64||w>4096||ht>4096)return new int[]{-1,-1};
            IntPtr dc=GetDC(h),mem=IntPtr.Zero,bmp=IntPtr.Zero,old=IntPtr.Zero;
            if(dc==IntPtr.Zero)return new int[]{-1,-1};
            try{
                mem=CreateCompatibleDC(dc);bmp=CreateCompatibleBitmap(dc,w,ht);
                if(mem==IntPtr.Zero||bmp==IntPtr.Zero)return new int[]{-1,-1};
                old=SelectObject(mem,bmp);if(old==IntPtr.Zero||old==new IntPtr(-1))return new int[]{-1,-1};
                bool rendered=PrintWindow(h,mem,3);SelectObject(mem,old);old=IntPtr.Zero;
                if(!rendered)return new int[]{-1,-1};
                var bmi=new BMI{Size=40,Width=w,Height=ht,Planes=1,BitCount=32,Compression=0,SizeImage=(uint)(w*ht*4)};
                byte[] pixels=new byte[w*ht*4];if(GetDIBits(mem,bmp,0,(uint)ht,pixels,ref bmi,0)!=ht)return new int[]{-1,-1};
                int chrome=0,accent=0;
                // BMP is bottom-up; inspect only known footer pixels (64 rows).
                for(int i=0;i<w*64*4;i+=4){
                    int blue=pixels[i],green=pixels[i+1],red=pixels[i+2];
                    if(red==233&&green==235&&blue==238)chrome++;
                    if(red==r&&green==g&&blue==b)accent++;
                }
                return new int[]{chrome,accent};
            }finally{
                if(old!=IntPtr.Zero&&old!=new IntPtr(-1))SelectObject(mem,old);
                if(bmp!=IntPtr.Zero)DeleteObject(bmp);if(mem!=IntPtr.Zero)DeleteDC(mem);ReleaseDC(h,dc);
            }
        }
    }
}
'@
}
function Wait-For([scriptblock]$Condition,[int]$Milliseconds,[string]$Failure) {
    $end=[DateTime]::UtcNow.AddMilliseconds($Milliseconds)
    do{if(& $Condition){return};Start-Sleep -Milliseconds 50}while([DateTime]::UtcNow -lt $end)
    throw $Failure
}
function Start-Exact([string]$Arguments,[string]$ProfilePath) {
    $old=[Environment]::GetEnvironmentVariable('PRISM_QA_PROFILE','Process')
    [Environment]::SetEnvironmentVariable('PRISM_QA_PROFILE',$ProfilePath,'Process')
    try{Start-Process -FilePath $exe.FullName -WorkingDirectory $exe.DirectoryName -ArgumentList $Arguments -WindowStyle Hidden -PassThru}
    finally{[Environment]::SetEnvironmentVariable('PRISM_QA_PROFILE',$old,'Process')}
}
function Find-Owned($p) {
    $h=[IntPtr]::Zero;$end=[DateTime]::UtcNow.AddSeconds(12)
    do{
        if($p.HasExited){throw "Prism exited before native window ($($p.ExitCode))."}
        $h=[PrismAdvancedQa.Win]::Find([uint32]$p.Id)
        if($h -eq [IntPtr]::Zero){Start-Sleep -Milliseconds 25}
    }while($h -eq [IntPtr]::Zero -and [DateTime]::UtcNow -lt $end)
    if($h -eq [IntPtr]::Zero){throw 'Owned native window missing.'}
    if(-not[PrismAdvancedQa.Win]::Park($h,[uint32]$p.Id)){throw 'Could not park exact synthetic window.'}
    $h
}
function Finish-Owned($p,[IntPtr]$h,[switch]$RequireNormal) {
    $normal=$false
    if(-not $p.HasExited -and $h -ne [IntPtr]::Zero){
        $normal=[PrismAdvancedQa.Win]::Close($h,[uint32]$p.Id) -and $p.WaitForExit(10000)
    }elseif($p.HasExited){$normal=$true}
    if(-not $p.HasExited){$p.Kill();$null=$p.WaitForExit(5000)} # exact synthetic process spawned by us only
    $code=$p.ExitCode;$p.Dispose()
    if($RequireNormal -and (-not $normal -or $code -ne 0)){throw "Synthetic test process did not close normally (exit $code)."}
}
function Test-Offscreen([IntPtr]$h,[uint32]$pid32){
    $b=[PrismAdvancedQa.Win]::Bounds($h,$pid32)
    if($b[0] -gt -1000 -or $b[1] -gt -1000){
        $null=[PrismAdvancedQa.Win]::Park($h,$pid32)
        throw "QA window left isolated offscreen position during $script:AdvancedQaPhase : [$($b -join ',')], mode=$([PrismAdvancedQa.Win]::Mode($h,$pid32)), popup=$([PrismAdvancedQa.Win]::Popup($h,$pid32))."
    }
    $b
}
function Get-Geometry([IntPtr]$h,[uint32]$pid32){
    $size=[PrismAdvancedQa.Win]::ClientSize($h,$pid32)
    $children=@([PrismAdvancedQa.Win]::Children($h,$pid32,$true))
    $hostWindow=@($children|Where-Object {$_.ClassName -in @('Static','PrismVideoMatte') -and $_.X -eq 0 -and $_.Y -eq 0 -and $_.Width -eq $size[0]})
    $controlWindows=@($children|Where-Object {$_.Id -in (@(101..108)+@(201,202))})
    $visible=@($controlWindows|Where-Object VisibleStyle)
    [pscustomobject]@{
        Client=$size;Mode=[PrismAdvancedQa.Win]::Mode($h,$pid32);Topmost=[PrismAdvancedQa.Win]::Topmost($h,$pid32);Popup=[PrismAdvancedQa.Win]::Popup($h,$pid32)
        VideoHostCount=$hostWindow.Count;VideoHostHeight=if($hostWindow.Count -eq 1){$hostWindow[0].Height}else{-1}
        VisibleControls=$visible.Count;TotalControls=$controlWindows.Count;Bounds=(Test-Offscreen $h $pid32)
    }
}
function Test-Video {
    $p=Start-Exact ('"'+$video+'"') $profile;$h=[IntPtr]::Zero;$done=$false
    try{
        $h=Find-Owned $p;$pid32=[uint32]$p.Id
        $seek=[PrismAdvancedQa.Win]::ChildWindow($h,$pid32,201);$play=[PrismAdvancedQa.Win]::ChildWindow($h,$pid32,103)
        Wait-For -Milliseconds 7000 -Failure 'Long synthetic AVI did not start native playback.' -Condition {
            ([PrismAdvancedQa.Win]::Pos($h,$seek,$pid32) -gt 30) -and ([PrismAdvancedQa.Win]::Text($h,$play,$pid32) -eq 'Pause')
        }
        $script:AdvancedQaPhase='initial video normal';$normal=Get-Geometry $h $pid32
        if($normal.Mode -ne 0 -or $normal.TotalControls -ne 10 -or $normal.VisibleControls -ne 10 -or $normal.VideoHostCount -ne 1 -or ($normal.Client[1]-$normal.VideoHostHeight) -ne 64){throw 'Unexpected baseline native geometry.'}
        [PrismAdvancedQa.Win]::Key($h,$pid32,114) # F3 custom topmost
        Wait-For -Milliseconds 1200 -Failure 'Custom F3 topmost binding did not apply native topmost.' -Condition {[PrismAdvancedQa.Win]::Topmost($h,$pid32)}
        $script:AdvancedQaPhase='F3 topmost';$top=Get-Geometry $h $pid32
        [PrismAdvancedQa.Win]::Key($h,$pid32,114)
        Wait-For -Milliseconds 1200 -Failure 'Topmost toggle did not clear.' -Condition {-not[PrismAdvancedQa.Win]::Topmost($h,$pid32)}
        [PrismAdvancedQa.Win]::Key($h,$pid32,113) # F2 custom PiP
        Wait-For -Milliseconds 1600 -Failure 'Custom F2 PiP did not apply native compact topmost mode.' -Condition {
            [PrismAdvancedQa.Win]::Mode($h,$pid32) -eq 2 -and [PrismAdvancedQa.Win]::Topmost($h,$pid32)
        }
        $script:AdvancedQaPhase='F2 PiP entered';$pip=Get-Geometry $h $pid32
        if($pip.Bounds[2] -gt 700 -or $pip.Bounds[3] -gt 440 -or $pip.Bounds[2] -ge $normal.Bounds[2]){throw 'PiP did not shrink native window.'}
        [PrismAdvancedQa.Win]::Key($h,$pid32,113)
        Wait-For -Milliseconds 1600 -Failure 'PiP did not return to normal non-topmost window.' -Condition {
            [PrismAdvancedQa.Win]::Mode($h,$pid32) -eq 0 -and -not[PrismAdvancedQa.Win]::Topmost($h,$pid32)
        }
        $script:AdvancedQaPhase='F2 PiP restored';$restored=Get-Geometry $h $pid32
        if([Math]::Abs($restored.Bounds[2]-$normal.Bounds[2]) -gt 4 -or [Math]::Abs($restored.Bounds[3]-$normal.Bounds[3]) -gt 4){throw 'PiP did not restore original normal geometry.'}
        [PrismAdvancedQa.Win]::Key($h,$pid32,122) # F11
        Wait-For -Milliseconds 1600 -Failure 'Fullscreen did not apply native popup style.' -Condition {[PrismAdvancedQa.Win]::Popup($h,$pid32)}
        $script:AdvancedQaPhase='F11 fullscreen and auto-hide';$full=Get-Geometry $h $pid32
        Wait-For -Milliseconds 4800 -Failure 'Fullscreen auto-hide did not hide actual native controls / fill client.' -Condition {
            $g=Get-Geometry $h $pid32;$g.VisibleControls -eq 0 -and $g.VideoHostCount -eq 1 -and $g.VideoHostHeight -eq $g.Client[1]
        }
        $hidden=Get-Geometry $h $pid32
        [PrismAdvancedQa.Win]::Key($h,$pid32,32) # pause should reveal footer
        Wait-For -Milliseconds 1800 -Failure 'Pause did not reveal actual fullscreen footer.' -Condition {
            $g=Get-Geometry $h $pid32;$g.VisibleControls -eq 10 -and ([PrismAdvancedQa.Win]::Text($h,$play,$pid32) -eq 'Play')
        }
        $revealed=Get-Geometry $h $pid32
        [PrismAdvancedQa.Win]::Key($h,$pid32,27) # fixed Escape
        Wait-For -Milliseconds 1600 -Failure 'Escape did not leave fullscreen popup style.' -Condition {-not[PrismAdvancedQa.Win]::Popup($h,$pid32)}
        $script:AdvancedQaPhase='Escape fullscreen restored';$escaped=Get-Geometry $h $pid32
        # Native A-B via customized F5/F6/F7; actual playback positions, not just flags.
        [PrismAdvancedQa.Win]::Seek($h,$seek,$pid32,1000)
        Wait-For -Milliseconds 1500 -Failure 'Seek to point A failed.' -Condition {[Math]::Abs([PrismAdvancedQa.Win]::Pos($h,$seek,$pid32)-1000) -le 180}
        Start-Sleep -Milliseconds 250;[PrismAdvancedQa.Win]::Key($h,$pid32,116)
        [PrismAdvancedQa.Win]::Seek($h,$seek,$pid32,1500)
        Wait-For -Milliseconds 1500 -Failure 'Seek to point B failed.' -Condition {[Math]::Abs([PrismAdvancedQa.Win]::Pos($h,$seek,$pid32)-1500) -le 180}
        Start-Sleep -Milliseconds 250;[PrismAdvancedQa.Win]::Key($h,$pid32,117)
        [PrismAdvancedQa.Win]::Key($h,$pid32,32)
        Wait-For -Milliseconds 2500 -Failure 'A-B loop did not return to actual earlier media position.' -Condition {
            ([PrismAdvancedQa.Win]::Text($h,$play,$pid32) -eq 'Pause') -and ([PrismAdvancedQa.Win]::Pos($h,$seek,$pid32) -lt 1350)
        }
        $loopPosition=[PrismAdvancedQa.Win]::Pos($h,$seek,$pid32)
        [PrismAdvancedQa.Win]::Key($h,$pid32,118)
        Wait-For -Milliseconds 3600 -Failure 'Clearing A-B loop did not allow playback beyond B.' -Condition {[PrismAdvancedQa.Win]::Pos($h,$seek,$pid32) -gt 1600}
        [PrismAdvancedQa.Win]::Key($h,$pid32,32)
        Wait-For -Milliseconds 1400 -Failure 'Could not pause for frame step.' -Condition {[PrismAdvancedQa.Win]::Text($h,$play,$pid32) -eq 'Play'}
        $beforeStep=[PrismAdvancedQa.Win]::Pos($h,$seek,$pid32)
        [PrismAdvancedQa.Win]::Key($h,$pid32,115)
        Start-Sleep -Milliseconds 300
        $afterStep=[PrismAdvancedQa.Win]::Pos($h,$seek,$pid32)
        if([PrismAdvancedQa.Win]::Text($h,$play,$pid32) -ne 'Play'){throw 'Frame-step left player in running state.'}
        # Pause near midpoint and let normal WM_CLOSE save an opaque resume key.
        [PrismAdvancedQa.Win]::Seek($h,$seek,$pid32,5000)
        Wait-For -Milliseconds 1800 -Failure 'Resume checkpoint seek failed.' -Condition {[Math]::Abs([PrismAdvancedQa.Win]::Pos($h,$seek,$pid32)-5000) -le 180}
        Start-Sleep -Milliseconds 350
        $checkpoint=[PrismAdvancedQa.Win]::Pos($h,$seek,$pid32)
        $themeSamples=[PrismAdvancedQa.Win]::SampleTheme($h,$pid32,220,80,120)
        $p.Refresh();$ws=[Math]::Round($p.WorkingSet64/1MB,2);$private=[Math]::Round($p.PrivateMemorySize64/1MB,2)
        $done=$true
        [pscustomobject]@{
            Case='long geometric video';Normal=$normal;Topmost=$top;PiP=$pip;Restored=$restored;Fullscreen=$full;AutoHidden=$hidden;PausedRevealed=$revealed;Escaped=$escaped
            ActualLoopReturnPosition=$loopPosition;FrameStepBefore=$beforeStep;FrameStepAfter=$afterStep
            FrameStepNote='Native shortcut request and paused state only; VLC next-frame timestamp is not guaranteed.'
            ResumeCheckpointSlider=$checkpoint;ThemeLightChromePixels=$themeSamples[0];ThemeCustomAccentPixels=$themeSamples[1]
            WorkingSetMiB=$ws;PrivateBytesMiB=$private
        }
    }finally{Finish-Owned $p $h -RequireNormal:$done}
}
function Read-PrivateSettings {
    $raw=Get-Content -LiteralPath $settings -Raw
    if($raw.IndexOf('long-geometric.avi',[StringComparison]::OrdinalIgnoreCase) -ge 0 -or $raw.IndexOf('long-silent.wav',[StringComparison]::OrdinalIgnoreCase) -ge 0 -or $raw.IndexOf($fixtures,[StringComparison]::OrdinalIgnoreCase) -ge 0){throw 'Synthetic path or filename stored as plaintext in settings.'}
    if([IO.FileInfo]::new($settings).Length -gt 131072){throw 'Unexpected settings size.'}
    $data=$raw|ConvertFrom-Json
    if(-not $data.light_theme -or $data.accent -ne $config.accent -or -not $data.resume_enabled -or -not $data.auto_hide_fullscreen){throw 'Seeded theme/privacy configuration was not retained.'}
    $keys=@($data.resume)
    if($keys.Count -ne 1 -or $keys[0].key -cnotmatch '^[0-9a-f]{64}$' -or $keys[0].position -lt 16000 -or $keys[0].position -gt 20000){throw 'Expected one bounded opaque resumed-position record for synthetic video.'}
    foreach($record in $keys){if((@($record.PSObject.Properties.Name|Sort-Object) -join ',') -ne 'key,position'){throw 'Resume contains unexpected fields.'}}
    foreach($entry in $bindings){
        $match=@($data.shortcuts.entries|Where-Object {$_.action -eq $entry.action -and $_.key -eq $entry.key -and $_.modifiers -eq $entry.modifiers})
        if($match.Count -ne 1){throw ('Custom binding lost: '+$entry.action)}
    }
    [pscustomobject]@{SettingsHash=(Get-FileHash -LiteralPath $settings).Hash;SettingsBytes=(Get-Item -LiteralPath $settings).Length;ResumeKeyCount=$keys.Count;ResumePositionMs=$keys[0].position;HashOnly=$true;CustomBindingsRetained=$true;LightTheme=$data.light_theme;Accent=$data.accent}
}
function Test-Restart {
    $p=Start-Exact ('"'+$video+'"') $profile;$h=[IntPtr]::Zero;$done=$false
    try{
        $h=Find-Owned $p;$pid32=[uint32]$p.Id;$seek=[PrismAdvancedQa.Win]::ChildWindow($h,$pid32,201)
        Wait-For -Milliseconds 7000 -Failure 'Fresh process did not actually resume at saved synthetic midpoint.' -Condition {
            $pos=[PrismAdvancedQa.Win]::Pos($h,$seek,$pid32);$pos -ge 4400 -and $pos -le 6200
        }
        $position=[PrismAdvancedQa.Win]::Pos($h,$seek,$pid32)
        [PrismAdvancedQa.Win]::Key($h,$pid32,32)
        Start-Sleep -Milliseconds 120
        $themeSamples=[PrismAdvancedQa.Win]::SampleTheme($h,$pid32,220,80,120)
        [PrismAdvancedQa.Win]::Key($h,$pid32,114)
        Wait-For -Milliseconds 1200 -Failure 'Custom F3 binding not replayed after restart.' -Condition {[PrismAdvancedQa.Win]::Topmost($h,$pid32)}
        [PrismAdvancedQa.Win]::Key($h,$pid32,114)
        Wait-For -Milliseconds 1200 -Failure 'Restart F3 toggle did not clear.' -Condition {-not[PrismAdvancedQa.Win]::Topmost($h,$pid32)}
        $done=$true
        [pscustomobject]@{Case='isolated resume restart';ResumedSlider=$position;CustomKeyReplay=$true;ThemeLightChromePixels=$themeSamples[0];ThemeCustomAccentPixels=$themeSamples[1]}
    }finally{Finish-Owned $p $h -RequireNormal:$done}
}
function Test-Music {
    $p=Start-Exact ('"'+$audio+'"') $profile;$h=[IntPtr]::Zero;$done=$false
    try{
        $h=Find-Owned $p;$pid32=[uint32]$p.Id;$seek=[PrismAdvancedQa.Win]::ChildWindow($h,$pid32,201)
        Wait-For -Milliseconds 5500 -Failure 'Long silent PCM did not start.' -Condition {[PrismAdvancedQa.Win]::Pos($h,$seek,$pid32) -gt 30}
        $normal=Get-Geometry $h $pid32
        [PrismAdvancedQa.Win]::Key($h,$pid32,112) # F1 customized mini-player
        Wait-For -Milliseconds 1800 -Failure 'Customized music mode did not enter native compact topmost geometry.' -Condition {
            [PrismAdvancedQa.Win]::Mode($h,$pid32) -eq 1 -and [PrismAdvancedQa.Win]::Topmost($h,$pid32)
        }
        $script:AdvancedQaPhase='F1 compact music entered';$mini=Get-Geometry $h $pid32
        if($mini.Bounds[2] -gt 610 -or $mini.Bounds[3] -gt 320 -or $mini.Bounds[2] -ge $normal.Bounds[2]){throw 'Music mini-player did not shrink native window.'}
        [PrismAdvancedQa.Win]::Key($h,$pid32,112)
        Wait-For -Milliseconds 1800 -Failure 'Music mini-player did not restore non-topmost mode.' -Condition {
            [PrismAdvancedQa.Win]::Mode($h,$pid32) -eq 0 -and -not[PrismAdvancedQa.Win]::Topmost($h,$pid32)
        }
        $script:AdvancedQaPhase='F1 compact music restored';$restored=Get-Geometry $h $pid32
        if([Math]::Abs($restored.Bounds[2]-$normal.Bounds[2]) -gt 4 -or [Math]::Abs($restored.Bounds[3]-$normal.Bounds[3]) -gt 4){throw 'Music mode normal geometry not restored.'}
        $done=$true
        [pscustomobject]@{Case='local silent music compact';Normal=$normal;MiniPlayer=$mini;Restored=$restored}
    }finally{Finish-Owned $p $h -RequireNormal:$done}
}
# Integrated self-test exercises native internal menu/action paths without
# spoofing menu WM_COMMAND or sending any global input; own fresh QA profile.
$testProfile=Join-Path $fixtures 'qa-profile'
$test=Start-Exact ('--self-test "'+$fixtures+'"') $testProfile
try{
    if(-not $test.WaitForExit(120000)){$test.Kill();$null=$test.WaitForExit(5000);throw 'Advanced self-test timeout.'}
    $selfExit=$test.ExitCode
}finally{$test.Dispose()}
$selfPath=Join-Path $fixtures 'self-test.txt'
if($selfExit -ne 0 -or -not(Test-Path -LiteralPath $selfPath -PathType Leaf)){throw "Integrated advanced self-test failed ($selfExit) in $fixtures"}
$selfReport=Get-Content -LiteralPath $selfPath -Raw
if($selfReport -notmatch '^PASS'){throw 'Integrated self-test did not report PASS.'}
foreach($required in @('aspect/crop/zoom requests','signed audio/subtitle delays','A-B loop performed real seek','compact/PiP/topmost restored','fullscreen timer hides native controls','Independent actual timeline thumbnail','Video resume stored/restored at 18s')){
    if(-not $selfReport.Contains($required)){throw "Integrated report missing required advanced assertion: $required"}
}
$thumbnailMatch=[regex]::Match($selfReport,'Independent actual timeline thumbnail: (\d+)x(\d+), center RGB \[(\d+),\s*(\d+),\s*(\d+)\], decoded (\d+)ms')
if(-not $thumbnailMatch.Success){throw 'Actual thumbnail sample was not present in report.'}
$thumbnailSample=[ordered]@{
    Width=[int]$thumbnailMatch.Groups[1].Value;Height=[int]$thumbnailMatch.Groups[2].Value
    CenterRGB=@([int]$thumbnailMatch.Groups[3].Value,[int]$thumbnailMatch.Groups[4].Value,[int]$thumbnailMatch.Groups[5].Value)
    DecodedPositionMs=[int]$thumbnailMatch.Groups[6].Value
}
if($thumbnailSample.Width -le 0 -or $thumbnailSample.Height -le 0 -or $thumbnailSample.CenterRGB[0] -lt 100 -or
   $thumbnailSample.CenterRGB[1] -gt 130 -or $thumbnailSample.CenterRGB[2] -lt 150 -or
   [Math]::Abs($thumbnailSample.DecodedPositionMs-18000) -gt 2000){throw 'Thumbnail sample does not match the independently generated violet media field.'}
$internalPrefs=Join-Path $testProfile 'settings.json'
$internalRaw=Get-Content -LiteralPath $internalPrefs -Raw
$internal=$internalRaw|ConvertFrom-Json
if($internalRaw.IndexOf('long-geometric.avi',[StringComparison]::OrdinalIgnoreCase) -ge 0 -or
   @($internal.resume).Count -ne 1 -or $internal.resume[0].key -cnotmatch '^[0-9a-f]{64}$' -or
   $internal.resume[0].position -ne 18000 -or -not $internal.light_theme -or
   $internal.accent -ne (120 -bor (80 -shl 8) -bor (190 -shl 16))){throw 'Integrated isolated self-test resume/theme fixture mismatch.'}
# Inspect only the actual native GDI frame rendered by the self-test, not a desktop screenshot.
$lightFile=Join-Path $fixtures 'render-light-theme.bmp'
$bmp=[IO.File]::ReadAllBytes($lightFile)
if($bmp.Length -lt 54 -or $bmp[0] -ne 66 -or $bmp[1] -ne 77){throw 'Native light theme BMP missing or invalid.'}
$off=[BitConverter]::ToUInt32($bmp,10);$bw=[BitConverter]::ToInt32($bmp,18);$bh=[BitConverter]::ToInt32($bmp,22);$bpp=[BitConverter]::ToUInt16($bmp,28)
if($bw -lt 100 -or [Math]::Abs($bh) -lt 64 -or $bpp -notin 24,32){throw 'Unexpected native light frame dimensions.'}
$stride=[int]([Math]::Ceiling($bw*$bpp/32)*4);$px=[int]($bpp/8)
if($off+[long]$stride*[Math]::Abs($bh) -gt $bmp.Length){throw 'Native light BMP byte bounds invalid.'}
$lightCount=0;$purpleCount=0
for($y=0;$y -lt 64;$y++){
    $row=if($bh -gt 0){$y}else{[Math]::Abs($bh)-1-$y}
    for($x=0;$x -lt $bw;$x++){
        $at=$off+$row*$stride+$x*$px
        if($bmp[$at] -eq 238 -and $bmp[$at+1] -eq 235 -and $bmp[$at+2] -eq 233){$lightCount++}
        if($bmp[$at] -eq 190 -and $bmp[$at+1] -eq 80 -and $bmp[$at+2] -eq 120){$purpleCount++}
    }
}
if($lightCount -lt 1000){throw 'Actual native Light theme frame does not contain expected chrome pixels.'}
$internalThemeFrame=[ordered]@{Width=$bw;Height=[Math]::Abs($bh);LightChromePixels=$lightCount;CustomAccentPixels=$purpleCount;FileSha256=(Get-FileHash -LiteralPath $lightFile).Hash}
# Only the app's deterministic own rendered fixture artifacts are inspected.
$renderFiles=@(Get-ChildItem -LiteralPath $fixtures -File|Where-Object Name -Match '^render-.*\.(bmp|png)$'|ForEach-Object{
    [pscustomobject]@{File=$_.Name;Bytes=$_.Length;SHA256=(Get-FileHash -LiteralPath $_.FullName).Hash}
})
$nativeVideo=Test-Video
$privateBefore=Read-PrivateSettings
$restart=Test-Restart
$privateAfter=Read-PrivateSettings
$music=Test-Music
if((Get-FileHash -LiteralPath $exe.FullName).Hash -ne $exeHash){throw 'Exact executable changed during QA.'}
$result=[ordered]@{
    Executable=$exe.FullName;ExecutableSha256=$exeHash;SyntheticFixtureDirectory=$fixtures
    SelfTestExit=$selfExit;IntegratedSelfTest=$selfReport;ThumbnailSample=$thumbnailSample;InternalThemeFrame=$internalThemeFrame;InternalSettingsSha256=(Get-FileHash -LiteralPath $internalPrefs).Hash;NativeVideo=$nativeVideo
    PrivateResumeBeforeRestart=$privateBefore;PrivateResumeAfterRestart=$privateAfter;Restart=$restart
    NativeMusic=$music;InitialSyntheticSettingsSha256=$initialSettingsHash;RenderedArtifacts=$renderFiles
    Note='Real owned offscreen native mode windows, native keyboard/slider messages, isolated hash-only settings restart. No global input or desktop capture. Theme pixel sampling uses PrintWindow of our HWND only; a non-rendering provider is reported honestly. Frame-step/sync/crop API requests do not guarantee perceived effect.'
}
$result|ConvertTo-Json -Depth 8|Set-Content -LiteralPath (Join-Path $fixtures 'advanced-native-report.json') -Encoding utf8
$result|ConvertTo-Json -Depth 8

