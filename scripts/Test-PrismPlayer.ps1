[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][string]$Executable,
    [string]$FixtureDirectory = (Join-Path ([IO.Path]::GetTempPath()) ('Prism-QA-'+[guid]::NewGuid().ToString('N'))),
    [switch]$CaptureScreenshot
)
$ErrorActionPreference = 'Stop'
# Always create a fresh synthetic fixture directory; never open user media.
$exe = Get-Item -LiteralPath ([IO.Path]::GetFullPath($Executable))
if ($exe.PSIsContainer -or ($exe.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $exe.Extension -ne '.exe' -or $exe.Name -notmatch '^prism[- ]player\.exe$') { throw 'Expected a regular Prism Player executable.' }
$fixtures = & (Join-Path $PSScriptRoot 'New-PrismFixtures.ps1') -Directory $FixtureDirectory
$fixtures = [IO.Path]::GetFullPath([string]$fixtures)
$expected = @{
    'silent.wav' = '262D1F34F300560A4C82BA8127DDEA9E1D72946F187FDBD3E8F70EE096077AEC'
    'geometric.avi' = 'A7CBA0EACFBE6EFBC7A512FF5CF7240571B6CF3E7FDE4FEC8EB9595799247AFC'
    'geometric.bmp' = '28FA3A9778C9A68C691BEB133C3B8CD3E076EDB2A27D9561DD6125EC97BE95CB'
    'geometric.srt' = '7EF10FEE773B3B7FF5BEA16D42DA945BD231C7282B82284D58969BDA1962B4C5'
    'local.m3u' = '94613B1E996B2E7909B9241BE306F046B6AC84B1B4FF7522609F5915347B2F7E'
}
foreach($entry in $expected.GetEnumerator()) {
    if ((Get-FileHash -LiteralPath (Join-Path $fixtures $entry.Key) -Algorithm SHA256).Hash -ne $entry.Value) {
        throw ('Synthetic fixture integrity check failed: '+$entry.Key)
    }
}
if (-not ('PrismSmoke.Native' -as [type])) {
Add-Type -TypeDefinition @'
using System;
using System.IO;
using System.Text;
using System.Runtime.InteropServices;
namespace PrismSmoke {
    public static class Native {
        private delegate bool EnumProc(IntPtr h,IntPtr p);
        [DllImport("user32.dll")] private static extern bool EnumWindows(EnumProc f,IntPtr p);
        [DllImport("user32.dll")] private static extern bool EnumChildWindows(IntPtr h,EnumProc f,IntPtr p);
        [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr h,out uint pid);
        [DllImport("user32.dll",CharSet=CharSet.Unicode)] private static extern int GetWindowText(IntPtr h,StringBuilder s,int n);
        [DllImport("user32.dll",CharSet=CharSet.Unicode)] private static extern int GetClassName(IntPtr h,StringBuilder s,int n);
        [DllImport("user32.dll")] private static extern bool GetWindowRect(IntPtr h,out RECT r);
        [DllImport("user32.dll")] private static extern bool GetClientRect(IntPtr h,out RECT r);
        [DllImport("user32.dll")] private static extern bool PostMessage(IntPtr h,uint msg,IntPtr w,IntPtr l);
        [DllImport("user32.dll")] private static extern bool PrintWindow(IntPtr hwnd,IntPtr dc,uint flags);
        [DllImport("user32.dll")] private static extern IntPtr GetDC(IntPtr h);
        [DllImport("user32.dll")] private static extern int ReleaseDC(IntPtr h,IntPtr dc);
        [DllImport("gdi32.dll")] private static extern IntPtr CreateCompatibleDC(IntPtr h);
        [DllImport("gdi32.dll")] private static extern IntPtr CreateCompatibleBitmap(IntPtr h,int w,int height);
        [DllImport("gdi32.dll")] private static extern IntPtr SelectObject(IntPtr h,IntPtr o);
        [DllImport("gdi32.dll")] private static extern bool DeleteObject(IntPtr o);
        [DllImport("gdi32.dll")] private static extern bool DeleteDC(IntPtr h);
        [DllImport("gdi32.dll")] private static extern int GetDIBits(IntPtr dc,IntPtr bmp,uint start,uint lines,[Out] byte[] bits,ref BMI bmi,uint usage);
        [StructLayout(LayoutKind.Sequential)] private struct RECT { public int Left,Top,Right,Bottom; }
        [StructLayout(LayoutKind.Sequential)] private struct BMI {
            public uint Size; public int Width,Height; public ushort Planes,BitCount;
            public uint Compression,SizeImage; public int XPels,YPels; public uint Used,Important;
        }
        private static bool Own(IntPtr h,uint pid) { uint actual; GetWindowThreadProcessId(h,out actual); return actual==pid; }
        public static IntPtr Find(uint pid) {
            IntPtr hit=IntPtr.Zero;
            EnumWindows(delegate(IntPtr h,IntPtr p){
                if(!Own(h,pid)) return true;
                var text=new StringBuilder(512); GetWindowText(h,text,text.Capacity);
                var cls=new StringBuilder(128); GetClassName(h,cls,cls.Capacity); if(cls.ToString()=="PrismNativePlayer" && (text.ToString()=="Prism Player" || text.ToString().StartsWith("Prism Player ",StringComparison.Ordinal) || text.ToString().EndsWith(" Prism Player",StringComparison.Ordinal))) { hit=h; return false; }
                return true;
            },IntPtr.Zero);
            return hit;
        }
        public static int Children(IntPtr h,uint pid) {
            if(!Own(h,pid)) throw new InvalidOperationException("Window ownership changed");
            int count=0; EnumChildWindows(h,delegate(IntPtr c,IntPtr p){ if(Own(c,pid)) count++; return true; },IntPtr.Zero);
            return count;
        }
        public static string ClassName(IntPtr h,uint pid) {
            if(!Own(h,pid)) throw new InvalidOperationException("Window ownership changed");
            var s=new StringBuilder(256); GetClassName(h,s,s.Capacity); return s.ToString();
        }
        public static int[] Size(IntPtr h,uint pid) {
            RECT r; if(!Own(h,pid)||!GetWindowRect(h,out r)) throw new InvalidOperationException("Window unavailable");
            return new int[]{r.Right-r.Left,r.Bottom-r.Top};
        }
        public static bool Close(IntPtr h,uint pid) {
            return Own(h,pid)&&PostMessage(h,0x10,IntPtr.Zero,IntPtr.Zero);
        }
        // Render only our owned test window. Never capture the desktop or other apps.
        public static bool Capture(IntPtr h,uint pid,string dest) {
            RECT client; if(!Own(h,pid)||!GetClientRect(h,out client)) return false; int w=client.Right-client.Left,height=client.Bottom-client.Top;
            if(w<1||height<1||w>4096||height>4096) return false;
            IntPtr dc=GetDC(h),mem=IntPtr.Zero,bmp=IntPtr.Zero,old=IntPtr.Zero;
            if(dc==IntPtr.Zero) return false;
            try {
                mem=CreateCompatibleDC(dc); bmp=CreateCompatibleBitmap(dc,w,height);
                if(mem==IntPtr.Zero||bmp==IntPtr.Zero) return false;
                old=SelectObject(mem,bmp);
                if(old==IntPtr.Zero||old==new IntPtr(-1)) return false;
                bool rendered=PrintWindow(h,mem,1);
                SelectObject(mem,old); old=IntPtr.Zero;
                if(!rendered) return false;
                var bmi=new BMI{Size=40,Width=w,Height=height,Planes=1,BitCount=32,Compression=0,SizeImage=(uint)(w*height*4)};
                byte[] bits=new byte[w*height*4];
                if(GetDIBits(mem,bmp,0,(uint)height,bits,ref bmi,0)!=height) return false;
                // Uncompressed BMP; remove alpha because this is an opaque window.
                for(int i=3;i<bits.Length;i+=4) bits[i]=0xff;
                using(var writer=new BinaryWriter(new FileStream(dest,FileMode.CreateNew,FileAccess.Write,FileShare.None))) {
                    writer.Write((ushort)0x4d42); writer.Write((uint)(54+bits.Length)); writer.Write(0u); writer.Write(54u);
                    writer.Write(40u); writer.Write(w); writer.Write(height); writer.Write((ushort)1); writer.Write((ushort)32);
                    writer.Write(0u); writer.Write((uint)bits.Length); writer.Write(0); writer.Write(0); writer.Write(0u); writer.Write(0u);
                    writer.Write(bits);
                }
                return true;
            } finally {
                if(old!=IntPtr.Zero&&old!=new IntPtr(-1)) SelectObject(mem,old);
                if(bmp!=IntPtr.Zero) DeleteObject(bmp);
                if(mem!=IntPtr.Zero) DeleteDC(mem);
                ReleaseDC(h,dc);
            }
        }
    }
}
'@
}
function Start-Exact([string]$arguments) {
    $old = [Environment]::GetEnvironmentVariable('PRISM_QA_PROFILE','Process')
    [Environment]::SetEnvironmentVariable('PRISM_QA_PROFILE',$fixtures,'Process')
    try {
        $params=@{FilePath=$exe.FullName;WorkingDirectory=$exe.DirectoryName;WindowStyle='Hidden';PassThru=$true}
        if ($arguments) { $params.ArgumentList=$arguments }
        Start-Process @params
    } finally { [Environment]::SetEnvironmentVariable('PRISM_QA_PROFILE',$old,'Process') }
}
function Close-TestProcess($process,[IntPtr]$h) {
    # Only the Process object returned by this invocation and a matching HWND are touched.
    if($process.HasExited) { return }
    if($h -ne [IntPtr]::Zero) {
        if([PrismSmoke.Native]::Close($h,[uint32]$process.Id) -and $process.WaitForExit(10000)) { return }
    }
    # The test failed to close; stop only the synthetic process we started, never a name-based match.
    if(-not $process.HasExited) { $process.Kill(); $null=$process.WaitForExit(5000) }
    throw 'Test process did not close normally.'
}
function Invoke-Gui([string]$label,[string]$file) {
    $process=$null; $h=[IntPtr]::Zero; $report=$null
    try {
        $arguments = if($file) { '"' + $file + '"' } else { '' }
        $process=Start-Exact $arguments
        $deadline=[DateTime]::UtcNow.AddSeconds(15)
        do {
            if($process.HasExited) { throw "GUI exited early (code $($process.ExitCode))." }
            $h=[PrismSmoke.Native]::Find([uint32]$process.Id)
            if($h -eq [IntPtr]::Zero) { Start-Sleep -Milliseconds 100 }
        } while($h -eq [IntPtr]::Zero -and [DateTime]::UtcNow -lt $deadline)
        if($h -eq [IntPtr]::Zero) { throw 'Expected owned Prism Player window not found.' }
        Start-Sleep -Milliseconds 700
        if($process.HasExited) { throw 'GUI exited before sample.' }
        $process.Refresh()
        $size=[PrismSmoke.Native]::Size($h,[uint32]$process.Id)
        $children=[PrismSmoke.Native]::Children($h,[uint32]$process.Id)
        if($size[0] -lt 400 -or $size[1] -lt 300 -or $children -lt 1) { throw 'Expected native player layout not found.' }
        $shot=$null
        if($CaptureScreenshot) {
            $candidate=Join-Path $fixtures "native-$label.bmp"
            if([PrismSmoke.Native]::Capture($h,[uint32]$process.Id,$candidate)){ $shot=$candidate }
        }
        $report=[ordered]@{
            Case=$label; WindowClass=[PrismSmoke.Native]::ClassName($h,[uint32]$process.Id)
            Width=$size[0];Height=$size[1];OwnChildWindows=$children
            WorkingSetMiB=[Math]::Round($process.WorkingSet64/1MB,2)
            PrivateBytesMiB=[Math]::Round($process.PrivateMemorySize64/1MB,2)
            Screenshot=$shot
        }
    } finally {
        if($process) {
            try { Close-TestProcess $process $h } finally {
                if($process.HasExited -and $report) { $report.ExitCode=$process.ExitCode }
                $process.Dispose()
            }
        }
    }
    if($report.ExitCode -ne 0) { throw "GUI case $label returned nonzero exit code $($report.ExitCode)." }
    [pscustomobject]$report
}
$self=Start-Exact ('--self-test "'+$fixtures+'"')
try {
    if(-not $self.WaitForExit(60000)) {
        $self.Kill(); $null=$self.WaitForExit(5000); throw 'Self-test timed out.'
    }
    $selfExit=$self.ExitCode
} finally { $self.Dispose() }
$reportPath=Join-Path $fixtures 'self-test.txt'
if($selfExit -ne 0 -or -not (Test-Path -LiteralPath $reportPath -PathType Leaf) -or (Get-Item -LiteralPath $reportPath).Length -eq 0) {
    throw "Backend self-test failed or report missing (exit $selfExit). Fixture directory: $fixtures"
}
$cases=@(
    Invoke-Gui -label 'idle'
    Invoke-Gui -label 'wav' -file (Join-Path $fixtures 'silent.wav')
    Invoke-Gui -label 'avi' -file (Join-Path $fixtures 'geometric.avi')
)
$result=[ordered]@{
    Executable=$exe.FullName;ExecutableSha256=(Get-FileHash -LiteralPath $exe.FullName -Algorithm SHA256).Hash
    Fixtures=$fixtures;BackendExitCode=$selfExit;BackendReport=(Get-Content -LiteralPath $reportPath -Raw)
    Cases=$cases
    Note='Snapshot working set/private bytes are for one GUI process only; no protected media or user data tested. Window/closure checks are not a pixel-complete playback validation.'
}
$result | ConvertTo-Json -Depth 6 | Set-Content -LiteralPath (Join-Path $fixtures 'gui-smoke.json') -Encoding utf8
$result | ConvertTo-Json -Depth 6



