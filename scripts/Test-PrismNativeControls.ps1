[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][string]$Executable,
    [string]$FixtureDirectory=(Join-Path ([IO.Path]::GetTempPath()) ('Prism-Native-Controls-QA-'+[guid]::NewGuid().ToString('N')))
)
$ErrorActionPreference='Stop'
$exe=Get-Item -LiteralPath ([IO.Path]::GetFullPath($Executable))
if($exe.PSIsContainer -or ($exe.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $exe.Name -notmatch '^prism[- ]player\.exe$'){throw 'Expected regular Prism Player executable.'}
$fixtures=[string](& (Join-Path $PSScriptRoot 'New-PrismFixtures.ps1') -Directory $FixtureDirectory)
$expected=@{'silent.wav'='262D1F34F300560A4C82BA8127DDEA9E1D72946F187FDBD3E8F70EE096077AEC';'geometric.avi'='A7CBA0EACFBE6EFBC7A512FF5CF7240571B6CF3E7FDE4FEC8EB9595799247AFC'}
foreach($entry in $expected.GetEnumerator()){if((Get-FileHash -LiteralPath (Join-Path $fixtures $entry.Key)).Hash -ne $entry.Value){throw 'Synthetic fixture hash mismatch.'}}
if(-not ('PrismNativeControlsQa.Win' -as [type])){
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Text;
using System.Runtime.InteropServices;
namespace PrismNativeControlsQa {
    public static class Win {
        private delegate bool EnumProc(IntPtr h,IntPtr p);
        [DllImport("user32.dll")]private static extern bool EnumWindows(EnumProc f,IntPtr p);
        [DllImport("user32.dll")]private static extern uint GetWindowThreadProcessId(IntPtr h,out uint pid);
        [DllImport("user32.dll",CharSet=CharSet.Unicode)]private static extern int GetClassName(IntPtr h,StringBuilder s,int n);
        [DllImport("user32.dll")]private static extern IntPtr GetDlgItem(IntPtr h,int id);
        [DllImport("user32.dll")]private static extern IntPtr GetParent(IntPtr h);
        [DllImport("user32.dll")]private static extern int GetDlgCtrlID(IntPtr h);
        [DllImport("user32.dll")]private static extern int GetWindowLongW(IntPtr h,int index);
        [DllImport("user32.dll")]private static extern bool IsWindowEnabled(IntPtr h);
        [DllImport("user32.dll")]private static extern IntPtr GetNextDlgTabItem(IntPtr dialog,IntPtr h,bool previous);
        [DllImport("user32.dll",EntryPoint="SendMessageTimeoutW",SetLastError=true)]private static extern IntPtr SendMsg(IntPtr h,uint msg,UIntPtr w,IntPtr l,uint flags,uint timeout,out UIntPtr result);
        [DllImport("user32.dll",CharSet=CharSet.Unicode,EntryPoint="SendMessageTimeoutW",SetLastError=true)]private static extern IntPtr SendText(IntPtr h,uint msg,UIntPtr w,StringBuilder l,uint flags,uint timeout,out UIntPtr result);
        [DllImport("user32.dll")]private static extern bool SetWindowPos(IntPtr h,IntPtr z,int x,int y,int w,int height,uint flags);
        [DllImport("user32.dll")]private static extern bool PostMessage(IntPtr h,uint msg,IntPtr w,IntPtr l);
        [DllImport("oleacc.dll")]private static extern int AccessibleObjectFromWindow(IntPtr h,uint id,ref Guid iid,[MarshalAs(UnmanagedType.Interface)]out object value);
        [DllImport("user32.dll")]private static extern int GetGuiResources(IntPtr process,uint flags);
        [DllImport("user32.dll")]private static extern bool RedrawWindow(IntPtr h,IntPtr rect,IntPtr region,uint flags);
        public static bool Own(IntPtr h,uint pid){uint actual;GetWindowThreadProcessId(h,out actual);return h!=IntPtr.Zero&&actual==pid;}
        private static void Guard(IntPtr parent,IntPtr h,uint pid){
            if(!Own(parent,pid)||!Own(h,pid)||GetParent(h)!=parent)throw new InvalidOperationException("Control HWND ownership changed");
        }
        public static string ClassName(IntPtr h,uint pid){
            if(!Own(h,pid))throw new InvalidOperationException("HWND ownership changed");
            var s=new StringBuilder(256);GetClassName(h,s,s.Capacity);return s.ToString();
        }
        public static IntPtr Find(uint pid){
            IntPtr hit=IntPtr.Zero;
            EnumWindows(delegate(IntPtr h,IntPtr p){if(Own(h,pid)&&ClassName(h,pid)=="PrismNativePlayer"){hit=h;return false;}return true;},IntPtr.Zero);
            return hit;
        }
        public static bool Park(IntPtr h,uint pid){return Own(h,pid)&&SetWindowPos(h,IntPtr.Zero,-20000,-20000,0,0,0x1|0x4|0x10);}
        public static IntPtr Child(IntPtr parent,uint pid,int id){
            if(!Own(parent,pid))throw new InvalidOperationException("Root ownership changed");
            IntPtr child=GetDlgItem(parent,id);Guard(parent,child,pid);
            if(GetDlgCtrlID(child)!=id)throw new InvalidOperationException("Incorrect control id");
            return child;
        }
        public static object Accessible(IntPtr parent,IntPtr child,uint pid){Guard(parent,child,pid);Guid iid=new Guid("618736e0-3c3d-11cf-810c-00aa00389b71");object value;int hr=AccessibleObjectFromWindow(child,unchecked((uint)-4),ref iid,out value);if(hr<0)Marshal.ThrowExceptionForHR(hr);return value;}
        public static string Text(IntPtr parent,IntPtr child,uint pid){
            Guard(parent,child,pid);
            var text=new StringBuilder(512);UIntPtr result;
            if(SendText(child,0x000D,(UIntPtr)text.Capacity,text,2,1000,out result)==IntPtr.Zero)throw new InvalidOperationException("WM_GETTEXT timeout");
            return text.ToString();
        }
        public static bool TabStop(IntPtr parent,IntPtr child,uint pid){Guard(parent,child,pid);return (GetWindowLongW(child,-16)&0x00010000)!=0;}
        public static bool Enabled(IntPtr parent,IntPtr child,uint pid){Guard(parent,child,pid);return IsWindowEnabled(child);}
        private static long Send(IntPtr h,uint msg,ulong w,long l){
            UIntPtr r;if(SendMsg(h,msg,(UIntPtr)w,new IntPtr(l),2,1500,out r)==IntPtr.Zero)throw new InvalidOperationException("Native message timeout, 0x"+msg.ToString("X"));return unchecked((long)r.ToUInt64());
        }
        public static long TrackPos(IntPtr parent,IntPtr child,uint pid){
            Guard(parent,child,pid);return Send(child,0x400,0,0);
        }
        public static long TrackMin(IntPtr parent,IntPtr child,uint pid){Guard(parent,child,pid);return Send(child,0x401,0,0);}
        public static long TrackMax(IntPtr parent,IntPtr child,uint pid){Guard(parent,child,pid);return Send(child,0x402,0,0);}
        public static void Click(IntPtr parent,IntPtr child,uint pid){
            Guard(parent,child,pid);if(!IsWindowEnabled(child))throw new InvalidOperationException("Button disabled");
            Send(child,0x00F5,0,0); // BM_CLICK on actual native button, no global input.
        }
        public static void Key(IntPtr parent,IntPtr child,uint pid,uint vk){
            Guard(parent,child,pid);if(!IsWindowEnabled(child))throw new InvalidOperationException("Trackbar disabled");
            Send(child,0x100,vk,1);Send(child,0x101,vk,unchecked((int)0xc0000001));
        }
        public static int GdiObjects(IntPtr process){return GetGuiResources(process,0);}
        public static bool Repaint(IntPtr parent,IntPtr child,uint pid){Guard(parent,child,pid);return RedrawWindow(child,IntPtr.Zero,IntPtr.Zero,0x1|0x100);}
        public static void SetPositionAndNotify(IntPtr parent,IntPtr child,uint pid,int position){
            Guard(parent,child,pid);if(!IsWindowEnabled(child)||position<TrackMin(parent,child,pid)||position>TrackMax(parent,child,pid))throw new InvalidOperationException("Trackbar range");
            // Move the real trackbar, then send the same notifications the Win32
            // control emits when a user releases the thumb. No application-private API.
            Send(child,0x405,1,position);
            Guard(parent,child,pid);
            Send(parent,0x114,((ulong)position<<16)|5u,child.ToInt64()); // TB_THUMBTRACK
            Send(parent,0x114,((ulong)position<<16)|4u,child.ToInt64()); // TB_THUMBPOSITION
            Send(parent,0x114,8,child.ToInt64()); // TB_ENDTRACK
        }
        public static int[] TabOrder(IntPtr parent,IntPtr child,uint pid){
            Guard(parent,child,pid);
            var result=new List<int>();var seen=new HashSet<IntPtr>();
            IntPtr cur=child;
            for(int i=0;i<32;i++){
                IntPtr next=GetNextDlgTabItem(parent,cur,false);
                if(next==IntPtr.Zero||!Own(next,pid)||GetParent(next)!=parent||!seen.Add(next))break;
                result.Add(GetDlgCtrlID(next));cur=next;
            }
            return result.ToArray();
        }
        public static bool Close(IntPtr h,uint pid){return Own(h,pid)&&PostMessage(h,0x10,IntPtr.Zero,IntPtr.Zero);}
    }
}
'@
}
$uiAutomationAvailable=$false
try {
    Add-Type -AssemblyName UIAutomationClient -ErrorAction Stop
    Add-Type -AssemblyName UIAutomationTypes -ErrorAction Stop
    $uiAutomationAvailable=$null -ne ('System.Windows.Automation.AutomationElement' -as [type])
} catch {}
${msaaAvailable}=$false
try{
    Add-Type -AssemblyName Accessibility -ErrorAction Stop
    if(-not ('PrismMsaaReader' -as [type])){
        Add-Type -TypeDefinition 'public static class PrismMsaaReader { public static object[] Read(object value) { var a=(Accessibility.IAccessible)value; return new object[]{a.get_accName(0),a.get_accRole(0),a.get_accState(0)}; } }' -ReferencedAssemblies ([Accessibility.IAccessible].Assembly.Location) -IgnoreWarnings -WarningAction SilentlyContinue -ErrorAction Stop
    }
    $msaaAvailable=$null -ne ('PrismMsaaReader' -as [type])
}catch{}
function Wait-For([scriptblock]$Condition,[int]$Milliseconds,[string]$Failure) {
    $end=[DateTime]::UtcNow.AddMilliseconds($Milliseconds)
    do{
        if(& $Condition){return}
        Start-Sleep -Milliseconds 35
    }while([DateTime]::UtcNow -lt $end)
    throw $Failure
}
function Test-Controls([string]$label,[string]$file) {
    $oldProfile=[Environment]::GetEnvironmentVariable('PRISM_QA_PROFILE','Process')
    [Environment]::SetEnvironmentVariable('PRISM_QA_PROFILE',$fixtures,'Process')
    try{
        $p=Start-Process -FilePath $exe.FullName -WorkingDirectory $exe.DirectoryName -ArgumentList ('"'+$file+'"') -WindowStyle Hidden -PassThru
    }finally{[Environment]::SetEnvironmentVariable('PRISM_QA_PROFILE',$oldProfile,'Process')}
    $h=[IntPtr]::Zero
    try{
        $deadline=[DateTime]::UtcNow.AddSeconds(12)
        do{
            if($p.HasExited){throw "Prism exited early in $label."}
            $h=[PrismNativeControlsQa.Win]::Find([uint32]$p.Id)
            if($h -eq [IntPtr]::Zero){Start-Sleep -Milliseconds 25}
        }while($h -eq [IntPtr]::Zero -and [DateTime]::UtcNow -lt $deadline)
        if($h -eq [IntPtr]::Zero){throw 'Owned native Prism parent window missing.'}
        $pid32=[uint32]$p.Id
        if(-not [PrismNativeControlsQa.Win]::Park($h,$pid32)){throw 'Could not park exact test window.'}
        $controls=@{}
        $expectedText=@{101='Open';102='Previous';103='Play|Pause';104='Stop';105='Next';106='Mute|Unmute';107='Fullscreen|Exit fullscreen';108='Settings';201='Seek';202='Volume'}
        # Creation can occur after Find() observes the top-level HWND.
        Wait-For -Milliseconds 2500 -Failure 'Required native child IDs did not appear.' -Condition {
            try{
                foreach($id in $expectedText.Keys){$controls[$id]=[PrismNativeControlsQa.Win]::Child($h,$pid32,[int]$id)}
                $true
            }catch{$false}
        }
        $inventory=@()
        foreach($id in @(101..108)+@(201,202)){
            $child=$controls[$id]
            $class=[PrismNativeControlsQa.Win]::ClassName($child,$pid32)
            if(($id -lt 200 -and $class -ine 'Button') -or ($id -ge 200 -and $class -ine 'msctls_trackbar32')){throw "Incorrect native class for ID $id : $class"}
            if(-not [PrismNativeControlsQa.Win]::TabStop($h,$child,$pid32)){throw "Missing WS_TABSTOP for ID $id."}
            $title=[PrismNativeControlsQa.Win]::Text($h,$child,$pid32)
            if($title -notmatch ('^(?:'+$expectedText[$id]+')$')){throw "Unexpected native text for ID $id : $title"}
            $inventory += [pscustomobject]@{ID=$id;Class=$class;Text=$title;TabStop=$true;Enabled=[PrismNativeControlsQa.Win]::Enabled($h,$child,$pid32)}
        }
        $play=$controls[103];$stop=$controls[104];$seek=$controls[201];$volume=$controls[202]
        if([PrismNativeControlsQa.Win]::TrackMin($h,$seek,$pid32) -ne 0 -or [PrismNativeControlsQa.Win]::TrackMax($h,$seek,$pid32) -ne 10000 -or
           [PrismNativeControlsQa.Win]::TrackMin($h,$volume,$pid32) -ne 0 -or [PrismNativeControlsQa.Win]::TrackMax($h,$volume,$pid32) -ne 100){throw 'Native trackbar ranges wrong.'}
        Wait-For -Milliseconds 3500 -Failure 'Seek trackbar did not advance during real synthetic playback.' -Condition {
            ([PrismNativeControlsQa.Win]::Enabled($h,$seek,$pid32)) -and
            ([PrismNativeControlsQa.Win]::TrackPos($h,$seek,$pid32) -gt 300) -and
            ([PrismNativeControlsQa.Win]::Text($h,$play,$pid32) -eq 'Pause')
        }
        [PrismNativeControlsQa.Win]::Click($h,$play,$pid32)
        Wait-For -Milliseconds 1500 -Failure 'BM_CLICK did not pause playback.' -Condition { [PrismNativeControlsQa.Win]::Text($h,$play,$pid32) -eq 'Play' }
        Start-Sleep -Milliseconds 220
        $paused=[PrismNativeControlsQa.Win]::TrackPos($h,$seek,$pid32)
        Start-Sleep -Milliseconds 280
        $still=[PrismNativeControlsQa.Win]::TrackPos($h,$seek,$pid32)
        if([Math]::Abs($paused-$still) -gt 150){throw 'Seek advanced while paused.'}
        # Native dialog-tab enumeration checks reachable enabled, visible tabstop order;
        # it is not an end-to-end keyboard accessibility certification.
        $tabOrder=@([PrismNativeControlsQa.Win]::TabOrder($h,$controls[101],$pid32))
        if($tabOrder.Count -lt 3 -or 201 -notin $tabOrder -or 202 -notin $tabOrder){throw "Tabstop order missing controls: $tabOrder"}
        # UI Automation queries are limited to exact owned child handles.
        $accessibility=@()
        if($uiAutomationAvailable){
            foreach($id in @(101..108)+@(201,202)){
                if(-not [PrismNativeControlsQa.Win]::Own($controls[$id],$pid32)){throw 'Accessibility ownership changed.'}
                try {
                    $element=[System.Windows.Automation.AutomationElement]::FromHandle($controls[$id])
                    $accessibility += [pscustomobject]@{ID=$id;Name=$element.Current.Name;Type=$element.Current.ControlType.ProgrammaticName;KeyboardFocusable=$element.Current.IsKeyboardFocusable}
                } catch { $accessibility += [pscustomobject]@{ID=$id;Unavailable=$_.Exception.Message} }
            }
        }
        $msaa=@()
        if($msaaAvailable){
            foreach($id in @(101..108)+@(201,202)){
                $acc=$null
                try{
                    $acc=[PrismNativeControlsQa.Win]::Accessible($h,$controls[$id],$pid32)
                    $props=[PrismMsaaReader]::Read($acc);$state=[int]$props[2]
                    $msaa += [pscustomobject]@{ID=$id;Name=$props[0];Role=[int]$props[1];State=$state;Focusable=($state -band 0x100000) -ne 0}
                }catch{$msaa += [pscustomobject]@{ID=$id;Unavailable=$_.Exception.Message}}
                finally{if($null -ne $acc -and [Runtime.InteropServices.Marshal]::IsComObject($acc)){$null=[Runtime.InteropServices.Marshal]::ReleaseComObject($acc)}}
            }
        }
        # Real trackbar key handling. Home sets zero and its native notifications
        # are routed to Prism. If off-screen focus-dependent key messages do not
        # change the volume, report that rather than pretending user keys occurred.
        $beforeVolume=[PrismNativeControlsQa.Win]::TrackPos($h,$volume,$pid32)
        [PrismNativeControlsQa.Win]::Key($h,$volume,$pid32,0x24)
        Start-Sleep -Milliseconds 240
        $keyboardVolume=[PrismNativeControlsQa.Win]::TrackPos($h,$volume,$pid32)
        # Repeated real control invalidation/paint plus bounded volume notifications
        # on the paused synthetic player; sample process GDI object counts.
        $gdiBefore=[PrismNativeControlsQa.Win]::GdiObjects($p.Handle)
        for($cycle=0;$cycle -lt 12;$cycle++){
            [PrismNativeControlsQa.Win]::SetPositionAndNotify($h,$volume,$pid32,(15+($cycle%6)*5))
            foreach($id in @(101..108)+@(201,202)){$null=[PrismNativeControlsQa.Win]::Repaint($h,$controls[$id],$pid32)}
        }
        Start-Sleep -Milliseconds 100
        $gdiAfter=[PrismNativeControlsQa.Win]::GdiObjects($p.Handle)
        if($gdiBefore -gt 0 -and $gdiAfter -gt ($gdiBefore+8)){throw "Unexpected GDI resource growth: $gdiBefore -> $gdiAfter"}
        [PrismNativeControlsQa.Win]::SetPositionAndNotify($h,$volume,$pid32,25)
        Wait-For -Milliseconds 1500 -Failure 'Native volume notification did not persist 25%.' -Condition { [PrismNativeControlsQa.Win]::TrackPos($h,$volume,$pid32) -eq 25 }
        Start-Sleep -Milliseconds 250
        if([PrismNativeControlsQa.Win]::TrackPos($h,$volume,$pid32) -ne 25){throw 'Volume was not retained across timer updates.'}
        [PrismNativeControlsQa.Win]::SetPositionAndNotify($h,$seek,$pid32,5500)
        Wait-For -Milliseconds 1500 -Failure 'Native seek notification did not move to expected media position.' -Condition { [Math]::Abs([PrismNativeControlsQa.Win]::TrackPos($h,$seek,$pid32)-5500) -le 400 }
        Start-Sleep -Milliseconds 250
        $seeked=[PrismNativeControlsQa.Win]::TrackPos($h,$seek,$pid32)
        if([Math]::Abs($seeked-5500) -gt 400){throw "Seek position did not persist through timer update: $seeked"}
        [PrismNativeControlsQa.Win]::Click($h,$play,$pid32)
        Wait-For -Milliseconds 1600 -Failure 'BM_CLICK did not resume and advance from native seek position.' -Condition {
            ([PrismNativeControlsQa.Win]::Text($h,$play,$pid32) -eq 'Pause') -and
            ([PrismNativeControlsQa.Win]::TrackPos($h,$seek,$pid32) -gt ($seeked+250))
        }
        $advanced=[PrismNativeControlsQa.Win]::TrackPos($h,$seek,$pid32)
        $p.Refresh();$workingSet=[Math]::Round($p.WorkingSet64/1MB,2);$private=[Math]::Round($p.PrivateMemorySize64/1MB,2)
        [PrismNativeControlsQa.Win]::Click($h,$stop,$pid32)
        Wait-For -Milliseconds 1500 -Failure 'Native Stop button did not reset/disable seek.' -Condition {
            -not [PrismNativeControlsQa.Win]::Enabled($h,$seek,$pid32) -and
            ([PrismNativeControlsQa.Win]::TrackPos($h,$seek,$pid32) -eq 0)
        }
        if(-not [PrismNativeControlsQa.Win]::Close($h,$pid32) -or -not $p.WaitForExit(10000)){throw 'Owned native process did not close normally.'}
        if($p.ExitCode -ne 0){throw "Owned process exit $($p.ExitCode)."}
        [pscustomobject]@{
            Case=$label;NativeControls=$inventory;DialogTabOrder=$tabOrder;UIAutomationAvailable=$uiAutomationAvailable;UIAutomation=$accessibility;MSAAAvailable=$msaaAvailable;MSAA=$msaa
            PausedPosition=$paused;StillPausedPosition=$still;NativeSeekTarget=5500;SeekedPosition=$seeked;ResumedPosition=$advanced
            VolumeBeforeKey=$beforeVolume;VolumeAfterHomeKey=$keyboardVolume;VolumeAfterThumbNotification=25
            GdiObjectsBeforeRepeatedControlPaints=$gdiBefore;GdiObjectsAfterRepeatedControlPaints=$gdiAfter;ControlPaintCycles=12
            NativePlayPauseResumeStop=$true;SeekResetAndDisabled=$true
            WorkingSetMiB=$workingSet;PrivateBytesMiB=$private;ExitCode=$p.ExitCode
        }
    }finally{
        if(-not $p.HasExited){
            if($h -ne [IntPtr]::Zero){$null=[PrismNativeControlsQa.Win]::Close($h,[uint32]$p.Id)}
            if(-not $p.WaitForExit(2000)){$p.Kill();$null=$p.WaitForExit(5000)} # only our launched QA process
        }
        $p.Dispose()
    }
}
$cases=@(Test-Controls -label 'silent PCM WAV' -file (Join-Path $fixtures 'silent.wav'); Test-Controls -label 'geometric AVI' -file (Join-Path $fixtures 'geometric.avi'))
$report=[ordered]@{
    Executable=$exe.FullName;ExecutableSha256=(Get-FileHash -LiteralPath $exe.FullName).Hash;SyntheticFixtureDirectory=$fixtures
    Cases=$cases;Note='Real Win32 child control classes/IDs, WS_TABSTOP and dialog traversal, BM_CLICK pause/resume/stop, actual trackbar positions and WM_HSCROLL routing. UIA queries limited to owned handles; not comprehensive accessibility certification. No capture, user files, or network.'
}
$report|ConvertTo-Json -Depth 7|Set-Content -LiteralPath (Join-Path $fixtures 'native-controls-report.json') -Encoding utf8
$report|ConvertTo-Json -Depth 7

