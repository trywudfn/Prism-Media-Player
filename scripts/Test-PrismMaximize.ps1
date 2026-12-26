[CmdletBinding()]
param([Parameter(Mandatory=$true)][string]$Executable,
[string]$FixtureDirectory=(Join-Path ([IO.Path]::GetTempPath()) ('Prism-Maximize-QA-'+[guid]::NewGuid().ToString('N'))))
$ErrorActionPreference='Stop'
$exe=Get-Item -LiteralPath ([IO.Path]::GetFullPath($Executable))
if($exe.PSIsContainer -or ($exe.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $exe.Name -notmatch '^prism(?:[- ][a-z0-9.]+)+\.exe$'){throw 'Expected regular Prism executable.'}
$fixture=[string](& (Join-Path $PSScriptRoot 'New-PrismFixtures.ps1') -Directory $FixtureDirectory)
$profile=Join-Path $fixture 'qa-profile-maximized';[IO.Directory]::CreateDirectory($profile)|Out-Null
[IO.File]::WriteAllText((Join-Path $profile 'settings.json'),'{"schema":1,"resume_enabled":false,"thumbnails":false,"auto_hide_fullscreen":false}')
Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.Text;
using System.Runtime.InteropServices;
using System.Threading;
using System.ComponentModel;
namespace PrismMaxQa{
public class Snapshot{
public string Phase,Style;public bool Zoomed,Visible;public int[] Outer,Client,Monitor,WorkArea,Normal;public uint ShowCmd;
}
public static class Win {
[StructLayout(LayoutKind.Sequential)]struct RECT{public int L,T,R,B;public int[] ToArray(){return new int[]{L,T,R,B};}}
[StructLayout(LayoutKind.Sequential)]struct POINT{public int X,Y;}
[StructLayout(LayoutKind.Sequential)]struct WP{public uint Length,Flags,ShowCmd;public POINT Min,Max;public RECT Normal;}
[StructLayout(LayoutKind.Sequential)]struct MI{public uint Size;public RECT Monitor,Work;public uint Flags;}
[StructLayout(LayoutKind.Sequential,CharSet=CharSet.Unicode)]struct SI{public uint cb;public string lpReserved,lpDesktop,lpTitle;public uint x,y,xSize,ySize,xCount,yCount,fill,flags;public ushort show,cbReserved;public IntPtr pReserved,hIn,hOut,hErr;}
[StructLayout(LayoutKind.Sequential)]struct PI{public IntPtr hProcess,hThread;public uint pid,tid;}
delegate bool EnumProc(IntPtr h,IntPtr p);
[DllImport("user32.dll",CharSet=CharSet.Unicode,SetLastError=true)]static extern IntPtr CreateDesktopW(string name,IntPtr dev,IntPtr mode,uint flags,uint access,IntPtr sec);
[DllImport("user32.dll",SetLastError=true)]static extern bool CloseDesktop(IntPtr desktop);
[DllImport("user32.dll",SetLastError=true)]static extern bool EnumDesktopWindows(IntPtr d,EnumProc f,IntPtr p);
[DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)]static extern bool CreateProcessW(string file,StringBuilder cmd,IntPtr proc,IntPtr thread,bool inherit,uint flags,IntPtr env,string cwd,ref SI si,out PI pi);
[DllImport("kernel32.dll")]static extern bool CloseHandle(IntPtr h);
[DllImport("kernel32.dll")]static extern uint WaitForSingleObject(IntPtr h,uint ms);
[DllImport("kernel32.dll")]static extern bool TerminateProcess(IntPtr h,uint code);
[DllImport("kernel32.dll")]static extern bool GetExitCodeProcess(IntPtr h,out uint code);
[DllImport("user32.dll")]static extern uint GetWindowThreadProcessId(IntPtr h,out uint pid);
[DllImport("user32.dll",CharSet=CharSet.Unicode)]static extern int GetClassName(IntPtr h,StringBuilder name,int size);
[DllImport("user32.dll")]static extern bool GetWindowRect(IntPtr h,out RECT r);
[DllImport("user32.dll")]static extern bool GetClientRect(IntPtr h,out RECT r);
[DllImport("user32.dll")]static extern bool ClientToScreen(IntPtr h,ref POINT p);
[DllImport("user32.dll")]static extern bool GetWindowPlacement(IntPtr h,ref WP p);
[DllImport("user32.dll")]static extern IntPtr MonitorFromWindow(IntPtr h,uint flags);
[DllImport("user32.dll",CharSet=CharSet.Unicode)]static extern bool GetMonitorInfoW(IntPtr m,ref MI info);
[DllImport("user32.dll")]static extern int GetWindowLongW(IntPtr h,int index);
[DllImport("user32.dll")]static extern bool IsZoomed(IntPtr h);
[DllImport("user32.dll")]static extern bool IsWindowVisible(IntPtr h);
[DllImport("user32.dll")]static extern bool ShowWindowAsync(IntPtr h,int cmd);
[DllImport("user32.dll",SetLastError=true)]static extern bool PostMessageW(IntPtr h,uint msg,UIntPtr w,IntPtr l);
static bool Own(IntPtr h,uint pid){uint actual;GetWindowThreadProcessId(h,out actual);return h!=IntPtr.Zero&&actual==pid;}
static IntPtr Find(IntPtr d,uint pid){IntPtr hit=IntPtr.Zero;EnumDesktopWindows(d,delegate(IntPtr h,IntPtr p){if(!Own(h,pid))return true;var n=new StringBuilder(128);GetClassName(h,n,n.Capacity);if(n.ToString()=="PrismNativePlayer"){hit=h;return false;}return true;},IntPtr.Zero);return hit;}
static void Guard(IntPtr h,uint pid){if(!Own(h,pid))throw new InvalidOperationException("HWND ownership changed.");}
static Snapshot Read(IntPtr h,uint pid,string phase){Guard(h,pid);RECT o,c;POINT pt=new POINT();WP p=new WP();p.Length=(uint)Marshal.SizeOf(typeof(WP));MI m=new MI();m.Size=(uint)Marshal.SizeOf(typeof(MI));if(!GetWindowRect(h,out o)||!GetClientRect(h,out c)||!ClientToScreen(h,ref pt)||!GetWindowPlacement(h,ref p)||!GetMonitorInfoW(MonitorFromWindow(h,2),ref m))throw new Win32Exception();
return new Snapshot{Phase=phase,Style=((uint)GetWindowLongW(h,-16)).ToString("X8"),Zoomed=IsZoomed(h),Visible=IsWindowVisible(h),Outer=o.ToArray(),Client=new int[]{pt.X,pt.Y,pt.X+c.R,pt.Y+c.B},Monitor=m.Monitor.ToArray(),WorkArea=m.Work.ToArray(),ShowCmd=p.ShowCmd,Normal=p.Normal.ToArray()};}
static void Key(IntPtr h,uint pid,uint vk){Guard(h,pid);if(!PostMessageW(h,0x100,(UIntPtr)vk,new IntPtr(1))||!PostMessageW(h,0x101,(UIntPtr)vk,new IntPtr(unchecked((int)0xc0000001))))throw new Win32Exception();}
public static Snapshot[] Run(string exe,string cwd){string name="PrismQa"+Guid.NewGuid().ToString("N");IntPtr d=CreateDesktopW(name,IntPtr.Zero,IntPtr.Zero,0,0x01ff,IntPtr.Zero);if(d==IntPtr.Zero)throw new Win32Exception();PI pi=new PI();IntPtr h=IntPtr.Zero;var results=new List<Snapshot>();try{
 SI si=new SI();si.cb=(uint)Marshal.SizeOf(typeof(SI));si.lpDesktop="WinSta0\\"+name;
 if(!CreateProcessW(exe,new StringBuilder("\""+exe+"\""),IntPtr.Zero,IntPtr.Zero,false,0,IntPtr.Zero,cwd,ref si,out pi))throw new Win32Exception();
 for(int i=0;i<200;i++){h=Find(d,pi.pid);if(h!=IntPtr.Zero&&IsWindowVisible(h))break;if(WaitForSingleObject(pi.hProcess,25)==0)throw new InvalidOperationException("Prism exited before window.");Thread.Sleep(25);}
 Guard(h,pi.pid);Thread.Sleep(250);results.Add(Read(h,pi.pid,"normal"));
 if(!ShowWindowAsync(h,3))throw new InvalidOperationException("ShowWindowAsync maximize failed.");
 for(int n=0;n<100&&!IsZoomed(h);n++)Thread.Sleep(30);
 Thread.Sleep(300);results.Add(Read(h,pi.pid,"maximized"));
 Key(h,pi.pid,0x7A);Thread.Sleep(800);results.Add(Read(h,pi.pid,"fullscreen"));
 Key(h,pi.pid,0x1B);Thread.Sleep(800);results.Add(Read(h,pi.pid,"restored"));
 if(!ShowWindowAsync(h,9))throw new InvalidOperationException("ShowWindowAsync restore failed.");for(int n=0;n<100&&IsZoomed(h);n++)Thread.Sleep(30);Thread.Sleep(300);results.Add(Read(h,pi.pid,"unmaximized"));return results.ToArray();
 }finally{if(pi.hProcess!=IntPtr.Zero){if(Own(h,pi.pid))PostMessageW(h,0x10,UIntPtr.Zero,IntPtr.Zero);if(WaitForSingleObject(pi.hProcess,6000)!=0){TerminateProcess(pi.hProcess,1);WaitForSingleObject(pi.hProcess,3000);}uint code;GetExitCodeProcess(pi.hProcess,out code);CloseHandle(pi.hProcess);CloseHandle(pi.hThread);if(code!=0)Console.WriteLine("Owned process exit "+code);} CloseDesktop(d);}
}
}
}
'@
$old=[Environment]::GetEnvironmentVariable('PRISM_QA_PROFILE','Process')
[Environment]::SetEnvironmentVariable('PRISM_QA_PROFILE',$profile,'Process')
try{$samples=@([PrismMaxQa.Win]::Run($exe.FullName,$exe.DirectoryName))}finally{[Environment]::SetEnvironmentVariable('PRISM_QA_PROFILE',$old,'Process')}
$report=[pscustomobject]@{Executable=$exe.FullName;Sha256=(Get-FileHash -LiteralPath $exe.FullName).Hash;Samples=$samples;Isolation='Private unswitched Win32 desktop; exact owned window; no user input or capture'}
$path=Join-Path $fixture 'maximize-report.json';$report|ConvertTo-Json -Depth 6 | Set-Content -LiteralPath $path
$path;$report|ConvertTo-Json -Depth 6

if($samples.Count -ne 5 -or -not $samples[1].Zoomed -or (($samples[2].Client -join ',') -ne ($samples[2].Monitor -join ',')) -or (($samples[2].Outer -join ',') -ne ($samples[2].Monitor -join ',')) -or -not $samples[3].Zoomed -or (($samples[3].Client -join ',') -ne ($samples[1].Client -join ',')) -or (($samples[3].Outer -join ',') -ne ($samples[1].Outer -join ',')) -or $samples[4].Zoomed -or (($samples[4].Outer -join ',') -ne ($samples[0].Outer -join ','))){throw 'Native maximized fullscreen or original placement restoration failed.'}