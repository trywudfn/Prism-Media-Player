[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][string]$Executable,
    [string]$FixtureDirectory=(Join-Path ([IO.Path]::GetTempPath()) ('Prism-Visual-QA-'+[guid]::NewGuid().ToString('N'))),
    [switch]$ExpectFixed
)
$ErrorActionPreference='Stop'
$exe=Get-Item -LiteralPath ([IO.Path]::GetFullPath($Executable))
if($exe.PSIsContainer -or ($exe.Attributes -band [IO.FileAttributes]::ReparsePoint) -or $exe.Name -notmatch '^prism(?:[- ]player|[- ]\d+\.\d+\.\d+)\.exe$'){throw 'Expected regular exact Prism executable or archived version.'}
$exeHash=(Get-FileHash -LiteralPath $exe.FullName).Hash
$fixtures=[string](& (Join-Path $PSScriptRoot 'New-PrismFixtures.ps1') -Directory $FixtureDirectory)
$profile=Join-Path $fixtures 'qa-profile-visual'
$null=New-Item -ItemType Directory -Path $profile
# Unique synthetic profile; deterministic dark rail colors and no thumbnail
# work competing during pixel/invalid-region measurement. Existing user
# preferences are never read or overwritten.
@{schema=1;light_theme=$false;accent=(133 -bor (186 -shl 8) -bor (213 -shl 16));resume_enabled=$false;thumbnails=$false;auto_hide_fullscreen=$false;always_on_top=$false}|
    ConvertTo-Json|Set-Content -LiteralPath (Join-Path $profile 'settings.json') -Encoding utf8
if(-not ('PrismVisualQa.Win' -as [type])){
Add-Type -TypeDefinition @'
using System;
using System.IO;
using System.Text;
using System.Collections.Generic;
using System.Diagnostics;
using System.Threading;
using System.Runtime.InteropServices;
namespace PrismVisualQa{
    public sealed class Child {
        public IntPtr Handle;public int Id;public string ClassName;public int X,Y,Width,Height;public bool VisibleStyle;public uint Style;
    }
    public sealed class Frame {
        public int Width,Height;public string Method;public bool ApiSucceeded;public byte[] Pixels;
        public int Pixel(int x,int y){if(x<0||x>=Width||y<0||y>=Height)return -1;int i=(y*Width+x)*4;return Pixels[i+2]|(Pixels[i+1]<<8)|(Pixels[i]<<16);}
        public string RGB(int x,int y){int c=Pixel(x,y);return c<0?"outside":String.Format("{0},{1},{2}",c&255,(c>>8)&255,(c>>16)&255);}
        public void Save(string p){
            using(var w=new BinaryWriter(new FileStream(p,FileMode.CreateNew,FileAccess.Write,FileShare.None))){
                w.Write((ushort)0x4d42);w.Write((uint)(54+Pixels.Length));w.Write(0u);w.Write(54u);w.Write(40u);
                w.Write(Width);w.Write(-Height);w.Write((ushort)1);w.Write((ushort)32);w.Write(0u);w.Write((uint)Pixels.Length);
                w.Write(0);w.Write(0);w.Write(0u);w.Write(0u);
                byte[] copy=(byte[])Pixels.Clone();for(int i=3;i<copy.Length;i+=4)copy[i]=255;w.Write(copy);
            }
        }
        public string Dominant(){var d=new Dictionary<int,int>();for(int y=0;y<Height;y+=2)for(int x=0;x<Width;x+=2){int c=Pixel(x,y);int n;d.TryGetValue(c,out n);d[c]=n+1;}
            int max=0,best=0;foreach(var e in d)if(e.Value>max){best=e.Key;max=e.Value;}return String.Format("{0},{1},{2}:{3}",best&255,(best>>8)&255,(best>>16)&255,max);}
        public bool IsColor(int x,int y,int r,int g,int b,int tolerance){int c=Pixel(x,y);return c>=0&&Math.Abs((c&255)-r)<=tolerance&&Math.Abs(((c>>8)&255)-g)<=tolerance&&Math.Abs(((c>>16)&255)-b)<=tolerance;}
    }
    public sealed class Rail {
        public bool Recognized;public int AccentPixels,ChannelPixels,Segments,Transitions,First,Last;
        public double ObservedFraction,ExpectedFraction;public int UnexpectedInteriorPixels;public bool Clean;
    }
    public sealed class Updates {
        public int Polls,Nonempty,Full,Partial,Complex,MinWidth,MaxWidth,FullCenterRows;
    }
    public static class Writer{
        private static void Four(BinaryWriter w,string s){w.Write(Encoding.ASCII.GetBytes(s));}
        private static long Chunk(BinaryWriter w,string id){Four(w,id);long p=w.BaseStream.Position;w.Write(0u);return p;}
        private static void End(BinaryWriter w,long p){long end=w.BaseStream.Position,len=end-p-4;w.BaseStream.Position=p;w.Write((uint)len);w.BaseStream.Position=end;if((len&1)!=0)w.Write((byte)0);}
        private static long List(BinaryWriter w,string type){long p=Chunk(w,"LIST");Four(w,type);return p;}
        public static void Portrait(string path){
            const int width=54,height=96,fps=10,frames=360,stride=(width*3+3)&~3,size=stride*height;
            using(var w=new BinaryWriter(new FileStream(path,FileMode.CreateNew,FileAccess.Write,FileShare.None))){
                long root=Chunk(w,"RIFF");Four(w,"AVI ");long hdr=List(w,"hdrl");
                long avih=Chunk(w,"avih");w.Write((uint)(1000000/fps));w.Write((uint)(size*fps));w.Write(0u);w.Write(0x10u);w.Write((uint)frames);w.Write(0u);w.Write(1u);w.Write((uint)size);w.Write((uint)width);w.Write((uint)height);
                for(int i=0;i<4;i++)w.Write(0u);End(w,avih);
                long strl=List(w,"strl"),strh=Chunk(w,"strh");Four(w,"vids");Four(w,"DIB ");w.Write(0u);w.Write((ushort)0);w.Write((ushort)0);
                w.Write(0u);w.Write(1u);w.Write((uint)fps);w.Write(0u);w.Write((uint)frames);w.Write((uint)size);w.Write(UInt32.MaxValue);w.Write(0u);
                w.Write((short)0);w.Write((short)0);w.Write((short)width);w.Write((short)height);End(w,strh);
                long strf=Chunk(w,"strf");w.Write(40u);w.Write(width);w.Write(height);w.Write((ushort)1);w.Write((ushort)24);w.Write(0u);
                w.Write((uint)size);w.Write(0);w.Write(0);w.Write(0u);w.Write(0u);End(w,strf);End(w,strl);End(w,hdr);
                long movi=List(w,"movi"),start=movi+4;uint[] offsets=new uint[frames];byte[] pixels=new byte[size];
                for(int frame=0;frame<frames;frame++){
                    int phase=frame/120;byte[] red={36,164,218},green={186,74,128},blue={72,218,36};int mx=(frame/2)%(width-9);
                    for(int y=0;y<height;y++)for(int x=0;x<width;x++){
                        bool mark=y<7&&x>=mx&&x<mx+8;int i=(height-1-y)*stride+x*3;
                        pixels[i]=mark?(byte)248:blue[phase];pixels[i+1]=mark?(byte)248:green[phase];pixels[i+2]=mark?(byte)248:red[phase];
                    }
                    offsets[frame]=(uint)(w.BaseStream.Position-start);long data=Chunk(w,"00db");w.Write(pixels);End(w,data);
                }
                End(w,movi);long idx=Chunk(w,"idx1");foreach(uint offset in offsets){Four(w,"00db");w.Write(0x10u);w.Write(offset);w.Write((uint)size);}End(w,idx);End(w,root);
            }
        }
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
        [DllImport("user32.dll")]private static extern IntPtr GetDlgItem(IntPtr h,int id);
        [DllImport("user32.dll")]private static extern int GetDlgCtrlID(IntPtr h);
        [DllImport("user32.dll")]private static extern IntPtr GetParent(IntPtr h);
        [DllImport("user32.dll")]private static extern int GetWindowLongW(IntPtr h,int i);
        [DllImport("user32.dll")]private static extern bool GetWindowRect(IntPtr h,out RECT r);
        [DllImport("user32.dll")]private static extern bool GetClientRect(IntPtr h,out RECT r);
        [DllImport("user32.dll")]private static extern bool ScreenToClient(IntPtr h,ref POINT p);
        [DllImport("user32.dll")]private static extern bool SetWindowPos(IntPtr h,IntPtr z,int x,int y,int w,int ht,uint flags);
        [DllImport("user32.dll")]private static extern bool PostMessage(IntPtr h,uint msg,IntPtr w,IntPtr l);
        [DllImport("user32.dll",EntryPoint="SendMessageTimeoutW")]private static extern IntPtr SendMsg(IntPtr h,uint msg,UIntPtr w,IntPtr l,uint flags,uint timeout,out UIntPtr result);
        [DllImport("user32.dll")]private static extern bool IsIconic(IntPtr h);
        [DllImport("user32.dll")]private static extern bool ShowWindowAsync(IntPtr h,int cmd);
        [DllImport("user32.dll")]private static extern IntPtr GetDC(IntPtr h);
        [DllImport("user32.dll")]private static extern int ReleaseDC(IntPtr h,IntPtr dc);
        [DllImport("user32.dll")]private static extern bool PrintWindow(IntPtr h,IntPtr dc,uint flags);
        [DllImport("user32.dll")]private static extern uint GetSysColor(int index);
        [DllImport("user32.dll")]private static extern int GetUpdateRgn(IntPtr h,IntPtr r,bool erase);
        [DllImport("gdi32.dll")]private static extern IntPtr CreateCompatibleDC(IntPtr dc);
        [DllImport("gdi32.dll")]private static extern IntPtr CreateDIBSection(IntPtr dc,ref BMI bmi,uint usage,out IntPtr bits,IntPtr section,uint offset);
        [DllImport("gdi32.dll")]private static extern IntPtr SelectObject(IntPtr dc,IntPtr o);
        [DllImport("gdi32.dll")]private static extern bool DeleteObject(IntPtr o);
        [DllImport("gdi32.dll")]private static extern bool DeleteDC(IntPtr dc);
        [DllImport("gdi32.dll")]private static extern bool BitBlt(IntPtr dest,int x,int y,int w,int h,IntPtr src,int sx,int sy,uint op);
        [DllImport("gdi32.dll")]private static extern IntPtr CreateRectRgn(int x1,int y1,int x2,int y2);
        [DllImport("gdi32.dll")]private static extern int GetRgnBox(IntPtr r,out RECT rect);
        [DllImport("gdi32.dll")]private static extern bool PtInRegion(IntPtr r,int x,int y);

        public static bool Own(IntPtr h,uint pid){uint actual;GetWindowThreadProcessId(h,out actual);return h!=IntPtr.Zero&&actual==pid;}
        private static void Guard(IntPtr h,uint pid){if(!Own(h,pid))throw new InvalidOperationException("HWND ownership changed");}
        private static void GuardOffscreen(IntPtr root,uint pid){
            Guard(root,pid);RECT r;
            if(!GetWindowRect(root,out r)||r.Right>-1000||r.Bottom>-1000)throw new InvalidOperationException("Owned root is not safely offscreen");
        }
        private static void GuardChild(IntPtr root,IntPtr child,uint pid){Guard(root,pid);Guard(child,pid);if(GetParent(child)!=root)throw new InvalidOperationException("Not a direct owned control");}
        private static string ClassName(IntPtr h){var s=new StringBuilder(256);GetClassName(h,s,s.Capacity);return s.ToString();}
        private static IntPtr RootFor(IntPtr root,IntPtr child,uint pid){
            Guard(root,pid);Guard(child,pid);IntPtr cur=child;
            for(int i=0;i<16;i++){if(cur==root)return root;cur=GetParent(cur);if(cur==IntPtr.Zero||!Own(cur,pid))break;}
            throw new InvalidOperationException("Capture target is outside exact owned fixture tree");
        }
        private static long Send(IntPtr h,uint msg,ulong w,long l){UIntPtr r;if(SendMsg(h,msg,(UIntPtr)w,new IntPtr(l),2,2000,out r)==IntPtr.Zero)throw new InvalidOperationException("Owned message timeout");return unchecked((long)r.ToUInt64());}
        public static IntPtr Find(uint pid){IntPtr hit=IntPtr.Zero;EnumWindows(delegate(IntPtr h,IntPtr p){if(Own(h,pid)&&ClassName(h)=="PrismNativePlayer"){hit=h;return false;}return true;},IntPtr.Zero);return hit;}
        public static bool Park(IntPtr root,uint pid){Guard(root,pid);return SetWindowPos(root,IntPtr.Zero,-20000,-20000,0,0,1|4|16);}
        public static bool ShowParked(IntPtr root,uint pid){GuardOffscreen(root,pid);return SetWindowPos(root,IntPtr.Zero,-20000,-20000,0,0,1|4|16|64);}
        public static bool Resize(IntPtr root,uint pid,int w,int h){GuardOffscreen(root,pid);return SetWindowPos(root,IntPtr.Zero,0,0,w,h,2|4|16);}
        public static int[] Bounds(IntPtr h,uint pid){Guard(h,pid);RECT r;if(!GetWindowRect(h,out r))throw new InvalidOperationException("Bounds");return new int[]{r.Left,r.Top,r.Right-r.Left,r.Bottom-r.Top};}
        public static IntPtr Control(IntPtr root,uint pid,int id){Guard(root,pid);IntPtr c=GetDlgItem(root,id);GuardChild(root,c,pid);return c;}
        public static int Pos(IntPtr root,IntPtr c,uint pid){GuardChild(root,c,pid);return (int)Send(c,0x400,0,0);}
        public static void Seek(IntPtr root,IntPtr c,uint pid,int pos){
            GuardChild(root,c,pid);GuardOffscreen(root,pid);if(pos<0||pos>10000)throw new ArgumentOutOfRangeException();
            Send(c,0x405,1,pos); // Native thumb geometry updates, as for control interaction.
            Send(root,0x114,((ulong)pos<<16)|5u,c.ToInt64());Send(root,0x114,((ulong)pos<<16)|4u,c.ToInt64());Send(root,0x114,8,c.ToInt64());
        }
        public static void Key(IntPtr root,uint pid,uint vk){GuardOffscreen(root,pid);Send(root,0x100,vk,1);Send(root,0x101,vk,unchecked((int)0xc0000001));}
        public static bool Minimize(IntPtr root,uint pid){GuardOffscreen(root,pid);return ShowWindowAsync(root,7);}
        public static bool Restore(IntPtr root,uint pid){Guard(root,pid);return ShowWindowAsync(root,4);}
        public static bool Minimized(IntPtr root,uint pid){Guard(root,pid);return IsIconic(root);}
        public static bool Popup(IntPtr root,uint pid){Guard(root,pid);return (unchecked((uint)GetWindowLongW(root,-16))&0x80000000u)!=0;}
        public static bool Close(IntPtr root,uint pid){return Own(root,pid)&&PostMessage(root,0x10,IntPtr.Zero,IntPtr.Zero);}
        public static string SystemFrameColor(){uint c=GetSysColor(6);return String.Format("{0},{1},{2}",c&255,(c>>8)&255,(c>>16)&255);}
        public static bool VisibleStyle(IntPtr h,uint pid){Guard(h,pid);return (unchecked((uint)GetWindowLongW(h,-16))&0x10000000u)!=0;}
        public static Child[] Children(IntPtr host,uint pid,bool direct){
            Guard(host,pid);var a=new List<Child>();
            EnumChildWindows(host,delegate(IntPtr h,IntPtr p){
                if(!Own(h,pid)||(direct&&GetParent(h)!=host))return true;
                RECT r;if(!GetWindowRect(h,out r))return true;POINT top=new POINT{X=r.Left,Y=r.Top},bottom=new POINT{X=r.Right,Y=r.Bottom};
                if(!ScreenToClient(host,ref top)||!ScreenToClient(host,ref bottom))return true;
                uint style=unchecked((uint)GetWindowLongW(h,-16));a.Add(new Child{Handle=h,Id=GetDlgCtrlID(h),ClassName=ClassName(h),X=top.X,Y=top.Y,Width=bottom.X-top.X,Height=bottom.Y-top.Y,VisibleStyle=(style&0x10000000u)!=0,Style=style});return true;
            },IntPtr.Zero);return a.ToArray();
        }
        // Capture only a particular HWND under the parked fixture. Print paths
        // render actual window code but force repaint; LiveDC does not repaint,
        // and can be unavailable for an offscreen/composited native surface.
        public static Frame Capture(IntPtr root,IntPtr target,uint pid,string method){
            GuardOffscreen(root,pid);RootFor(root,target,pid);RECT r;if(!GetClientRect(target,out r))throw new InvalidOperationException("Client bounds");
            int w=r.Right-r.Left,h=r.Bottom-r.Top;if(w<1||h<1||w>4096||h>4096)throw new InvalidOperationException("Capture size");
            IntPtr dc=IntPtr.Zero,bmp=IntPtr.Zero,old=IntPtr.Zero,ptr=IntPtr.Zero,src=IntPtr.Zero;
            try{
                dc=CreateCompatibleDC(IntPtr.Zero);if(dc==IntPtr.Zero)throw new InvalidOperationException("Memory DC");
                var bmi=new BMI{Size=40,Width=w,Height=-h,Planes=1,BitCount=32,Compression=0,SizeImage=(uint)(w*h*4)};
                bmp=CreateDIBSection(dc,ref bmi,0,out ptr,IntPtr.Zero,0);if(bmp==IntPtr.Zero||ptr==IntPtr.Zero)throw new InvalidOperationException("DIB");
                old=SelectObject(dc,bmp);if(old==IntPtr.Zero||old==new IntPtr(-1))throw new InvalidOperationException("Select DIB");
                byte[] bits=new byte[w*h*4];for(int i=0;i<bits.Length;i+=4){bits[i]=255;bits[i+1]=0;bits[i+2]=255;bits[i+3]=255;}Marshal.Copy(bits,0,ptr,bits.Length);
                bool ok=false;
                if(method=="PrintWindow"){ok=PrintWindow(target,dc,3);}
                else if(method=="WM_PRINTCLIENT"){
                    UIntPtr result;ok=SendMsg(target,0x318,(UIntPtr)unchecked((ulong)dc.ToInt64()),new IntPtr(4|8),2,2000,out result)!=IntPtr.Zero;
                }else if(method=="LiveDC"){
                    src=GetDC(target);if(src!=IntPtr.Zero)ok=BitBlt(dc,0,0,w,h,src,0,0,0x00cc0020);
                }else throw new ArgumentException("Capture method");
                Marshal.Copy(ptr,bits,0,bits.Length);
                return new Frame{Width=w,Height=h,Method=method,ApiSucceeded=ok,Pixels=bits};
            }finally{
                if(src!=IntPtr.Zero)ReleaseDC(target,src);
                if(old!=IntPtr.Zero&&old!=new IntPtr(-1))SelectObject(dc,old);
                if(bmp!=IntPtr.Zero)DeleteObject(bmp);if(dc!=IntPtr.Zero)DeleteDC(dc);
            }
        }
        public static Rail AnalyzeRail(Frame f,int pos){
            var rail=new Rail{ExpectedFraction=pos/10000.0,First=-1,Last=-1};
            int y=f.Height/2;int prev=0;bool sawAccent=false,sawChannel=false;
            for(int x=0;x<f.Width;x++){
                int kind=f.IsColor(x,y,133,186,213,3)?1:f.IsColor(x,y,74,76,80,3)?2:0;
                if(kind==0)continue;
                if(rail.First<0)rail.First=x;rail.Last=x;
                if(kind==1){rail.AccentPixels++;sawAccent=true;}else{rail.ChannelPixels++;sawChannel=true;}
                if(prev!=0&&prev!=kind)rail.Transitions++;
                if(prev!=kind)rail.Segments++;
                prev=kind;
            }
            int span=rail.Last-rail.First+1;
            // A full gray-only (or accent-only) rail is still recognizable native paint;
            // at a middle logical position it is a genuine wrong-fill result.
            rail.Recognized=f.ApiSucceeded&&span>=f.Width-45&&(rail.AccentPixels+rail.ChannelPixels)>=span-24&&(sawAccent||sawChannel);
            if(rail.First>=0&&rail.AccentPixels+rail.ChannelPixels>0){rail.ObservedFraction=(double)rail.AccentPixels/(rail.AccentPixels+rail.ChannelPixels);rail.UnexpectedInteriorPixels=span-rail.AccentPixels-rail.ChannelPixels;}
            rail.Clean=rail.Recognized&&sawAccent&&sawChannel&&rail.Transitions==1&&Math.Abs(rail.ObservedFraction-rail.ExpectedFraction)<0.075&&rail.UnexpectedInteriorPixels<=16;
            return rail;
        }
        // Query the actual target HWND's pending invalidation region without
        // erasing, painting, suspending threads, or changing the region.
        public static Updates SampleUpdates(IntPtr root,IntPtr ctl,uint pid,int milliseconds){
            GuardChild(root,ctl,pid);GuardOffscreen(root,pid);RECT client;if(!GetClientRect(ctl,out client))throw new InvalidOperationException("Client");
            int w=client.Right-client.Left,h=client.Bottom-client.Top;var s=new Updates{MinWidth=int.MaxValue};
            IntPtr region=CreateRectRgn(0,0,0,0);if(region==IntPtr.Zero)throw new InvalidOperationException("Region");
            try{
                Stopwatch clock=Stopwatch.StartNew();
                while(clock.ElapsedMilliseconds<milliseconds){
                    int kind=GetUpdateRgn(ctl,region,false);s.Polls++;
                    if(kind>=2){
                        RECT rect;if(GetRgnBox(region,out rect)>=2){
                            int width=rect.Right-rect.Left;s.Nonempty++;if(kind==3)s.Complex++;
                            s.MinWidth=Math.Min(s.MinWidth,width);s.MaxWidth=Math.Max(s.MaxWidth,width);
                            bool row=true;for(int x=0;x<w;x+=Math.Max(1,w/32))if(!PtInRegion(region,x,h/2)){row=false;break;}
                            if(row)s.FullCenterRows++;
                            if(rect.Left<=0&&rect.Right>=w&&rect.Top<=0&&rect.Bottom>=h&&row)s.Full++;else s.Partial++;
                        }
                    }
                    Thread.Sleep(1);
                }
            }finally{DeleteObject(region);}
            if(s.Nonempty==0)s.MinWidth=0;
            return s;
        }
    }
}
'@
}
$portrait=Join-Path $fixtures 'portrait-geometric.avi'
[PrismVisualQa.Writer]::Portrait($portrait)
$portraitHash=(Get-FileHash -LiteralPath $portrait).Hash
if($portraitHash -ne '8D6A7773E24731344F50C8361FD429218767A2C0953F7A7F3098F509C92669C2'){throw 'Synthetic portrait fixture hash mismatch.'}
function Wait-For([scriptblock]$Condition,[int]$Milliseconds,[string]$Failure) {
    $end=[DateTime]::UtcNow.AddMilliseconds($Milliseconds)
    do{if(& $Condition){return};Start-Sleep -Milliseconds 40}while([DateTime]::UtcNow -lt $end)
    throw $Failure
}
function Find-Video([IntPtr]$h,[uint32]$owner){
    $direct=@([PrismVisualQa.Win]::Children($h,$owner,$true))
    $hosts=@($direct|Where-Object {$_.ClassName -in 'Static','PrismVideoMatte' -and $_.X -eq 0 -and $_.Y -eq 0 -and $_.Width -gt 300 -and $_.Height -gt 150 -and $_.VisibleStyle})
    if($hosts.Count -ne 1){return $null}
    $hostWindow=$hosts[0]
    $nested=@([PrismVisualQa.Win]::Children($hostWindow.Handle,$owner,$false))
    $outputs=@($nested|Where-Object {$_.ClassName -like 'VLC video output *' -and $_.VisibleStyle -and $_.Width -gt 0 -and $_.Height -gt 0})
    if($outputs.Count -ne 1){return $null}
    [pscustomobject]@{Host=$hostWindow;Output=$outputs[0];Nested=$nested}
}
function Test-PortraitFit($video){
    if($null -eq $video){return $false}
    $v=$video.Host;$o=$video.Output;$left=$o.X;$right=$v.Width-$o.X-$o.Width
    return ($left -ge 30 -and $right -ge 30 -and [Math]::Abs($left-$right) -le 3 -and [Math]::Abs($o.Height-$v.Height) -le 2 -and [Math]::Abs($o.Width-$o.Height*54/96) -le 2)
}
function Capture-Phase([string]$phase,[IntPtr]$h,[uint32]$owner,[IntPtr]$seek){
    $video=Find-Video $h $owner
    if(-not $video){throw "No actual portrait VLC renderer at phase $phase."}
    $hostWindow=$video.Host;$output=$video.Output
    $leftBar=$output.X;$rightBar=$hostWindow.Width-$output.X-$output.Width
    if(-not(Test-PortraitFit $video)){throw "Portrait letterbox geometry/aspect invalid: $phase host=$($hostWindow.Width)x$($hostWindow.Height) output=$($output.Width)x$($output.Height) L=$leftBar R=$rightBar"}
    $matte=@();$rails=@()
    foreach($method in @('LiveDC','PrintWindow','WM_PRINTCLIENT')){ # live first, before any forced repaint
        $f=[PrismVisualQa.Win]::Capture($h,$hostWindow.Handle,$owner,$method)
        $leftX=[Math]::Max(1,[int]($leftBar/2));$rightX=[Math]::Min($f.Width-2,[int]($output.X+$output.Width+$rightBar/2))
        $midY=[int]($f.Height/2);$midX=[int]($f.Width/2)
        $centerGeometric=($f.IsColor($midX,$midY,36,186,72,18) -or $f.IsColor($midX,$midY,164,74,218,18) -or $f.IsColor($midX,$midY,218,128,36,18))
        $left=$f.RGB($leftX,$midY);$right=$f.RGB($rightX,$midY)
        $name="matte-$phase-$method.bmp"
        $f.Save((Join-Path $fixtures $name))
        $matte += [pscustomobject]@{Method=$method;ApiSucceeded=$f.ApiSucceeded;LeftRGB=$left;RightRGB=$right;CenterRGB=$f.RGB($midX,$midY);CenterMatchesPortrait=$centerGeometric;BothBlack=$left -eq '0,0,0' -and $right -eq '0,0,0';Dominant=$f.Dominant();Capture=$name}
        $pos=[PrismVisualQa.Win]::Pos($h,$seek,$owner)
        $railFrame=[PrismVisualQa.Win]::Capture($h,$seek,$owner,$method)
        $rail=[PrismVisualQa.Win]::AnalyzeRail($railFrame,$pos)
        $railName="rail-$phase-$method.bmp"
        $railFrame.Save((Join-Path $fixtures $railName))
        $rails += [pscustomobject]@{Method=$method;ApiSucceeded=$railFrame.ApiSucceeded;Position=$pos;RecognizedPalette=$rail.Recognized;CleanOneBoundary=$rail.Clean;Transitions=$rail.Transitions;UnexpectedInteriorPixels=$rail.UnexpectedInteriorPixels;AccentPixels=$rail.AccentPixels;ChannelPixels=$rail.ChannelPixels;ObservedFraction=[Math]::Round($rail.ObservedFraction,4);ExpectedFraction=[Math]::Round($rail.ExpectedFraction,4);Dominant=$railFrame.Dominant();Capture=$railName}
    }
    Write-Host ('Phase {0}: host={1} {2}x{3}, output={4},{5} {6}x{7}, bars={8}/{9}' -f $phase,$hostWindow.ClassName,$hostWindow.Width,$hostWindow.Height,$output.X,$output.Y,$output.Width,$output.Height,$leftBar,$rightBar)
    [pscustomobject]@{
        Phase=$phase;HostClass=$hostWindow.ClassName;HostStyle=('0x{0:X8}' -f $hostWindow.Style);ClipChildren=($hostWindow.Style -band 0x02000000) -ne 0
        HostWidth=$hostWindow.Width;HostHeight=$hostWindow.Height;ActualRenderer=@($video.Nested|Select-Object ClassName,X,Y,Width,Height,VisibleStyle)
        LeftBar=$leftBar;RightBar=$rightBar;Matte=$matte;Rails=$rails
    }
}
$old=[Environment]::GetEnvironmentVariable('PRISM_QA_PROFILE','Process')
[Environment]::SetEnvironmentVariable('PRISM_QA_PROFILE',$profile,'Process')
try{$p=Start-Process -FilePath $exe.FullName -WorkingDirectory $exe.DirectoryName -ArgumentList ('"'+$portrait+'"') -WindowStyle Hidden -PassThru}
finally{[Environment]::SetEnvironmentVariable('PRISM_QA_PROFILE',$old,'Process')}
$h=[IntPtr]::Zero;$normalExit=$false;$phases=@();$updates=$null;$liveRailSequence=@();$minimizeNote='not attempted'
try{
    $deadline=[DateTime]::UtcNow.AddSeconds(12)
    do{
        if($p.HasExited){throw "Prism exited early: $($p.ExitCode)"}
        $h=[PrismVisualQa.Win]::Find([uint32]$p.Id)
        if($h -eq [IntPtr]::Zero){Start-Sleep -Milliseconds 30}
    }while($h -eq [IntPtr]::Zero -and [DateTime]::UtcNow -lt $deadline)
    if($h -eq [IntPtr]::Zero){throw 'Owned native Prism window missing.'}
    $owner=[uint32]$p.Id
    if(-not[PrismVisualQa.Win]::Park($h,$owner)){throw 'Could not park exact native test window.'}
    if(-not[PrismVisualQa.Win]::ShowParked($h,$owner)){throw 'Could not atomically show exact window offscreen without activation.'}
    $seek=[PrismVisualQa.Win]::Control($h,$owner,201)
    Wait-For -Milliseconds 7000 -Failure 'Portrait synthetic playback not started.' -Condition {($null -ne (Find-Video $h $owner)) -and [PrismVisualQa.Win]::Pos($h,$seek,$owner) -gt 80}
    # Startup SW_HIDE's first ShowWindow can race the initial park/show. Re-show
    # atomically only once the real renderer and timer are active, never activate.
    if(-not[PrismVisualQa.Win]::ShowParked($h,$owner)){throw 'Could not show active exact renderer fixture offscreen.'}
    Start-Sleep -Milliseconds 250
    if(-not[PrismVisualQa.Win]::VisibleStyle($h,$owner)){throw 'Native parked visible style did not establish.'}
    # Middle rail fill allows both accent and neutral sections to be measured.
    [PrismVisualQa.Win]::Seek($h,$seek,$owner,3500)
    Wait-For -Milliseconds 1600 -Failure 'Native seek did not advance to portrait midpoint.' -Condition {[PrismVisualQa.Win]::Pos($h,$seek,$owner) -gt 3000}
    $pre=[PrismVisualQa.Win]::Pos($h,$seek,$owner)
    $u=[PrismVisualQa.Win]::SampleUpdates($h,$seek,$owner,2300)
    $post=[PrismVisualQa.Win]::Pos($h,$seek,$owner)
    if($post -le $pre){throw 'Synthetic playback did not advance during natural dirty-region sampling.'}
    $updates=[ordered]@{PositionBefore=$pre;PositionAfter=$post;Polls=$u.Polls;ObservedNonempty=$u.Nonempty;Full=$u.Full;Partial=$u.Partial;Complex=$u.Complex;MinWidth=$u.MinWidth;MaxWidth=$u.MaxWidth;FullCenterRows=$u.FullCenterRows}
    # Repeated non-repainting owned child DC samples during real playback.
    # Record actual corruption only when the Prism palette is recognizable.
    for($i=0;$i -lt 12;$i++){
        $pos=[PrismVisualQa.Win]::Pos($h,$seek,$owner)
        $frame=[PrismVisualQa.Win]::Capture($h,$seek,$owner,'LiveDC')
        $rail=[PrismVisualQa.Win]::AnalyzeRail($frame,$pos)
        $capture=$null
        if($rail.Recognized -and (-not $rail.Clean -or $i -eq 0)){
            $capture="live-rail-natural-$i.bmp";$frame.Save((Join-Path $fixtures $capture))
        }
        $liveRailSequence += [pscustomobject]@{Position=$pos;RecognizedPalette=$rail.Recognized;CleanOneBoundary=$rail.Clean;Transitions=$rail.Transitions;UnexpectedInteriorPixels=$rail.UnexpectedInteriorPixels;Capture=$capture}
        Start-Sleep -Milliseconds 90
    }
    $phases+=Capture-Phase 'playing' $h $owner $seek
    $phases|ConvertTo-Json -Depth 8|Set-Content -LiteralPath (Join-Path $fixtures 'partial-visual-phases.json') -Encoding utf8
    # Reposition the actual seek thumb without forcing test draw. Then sample the native paint.
    [PrismVisualQa.Win]::Seek($h,$seek,$owner,6500)
    Wait-For -Milliseconds 2400 -Failure 'Second native seek did not commit and naturally advance.' -Condition {[PrismVisualQa.Win]::Pos($h,$seek,$owner) -gt 6520}
    Start-Sleep -Milliseconds 150
    $phases+=Capture-Phase 'seeked' $h $owner $seek
    $phases|ConvertTo-Json -Depth 8|Set-Content -LiteralPath (Join-Path $fixtures 'partial-visual-phases.json') -Encoding utf8
    if(-not[PrismVisualQa.Win]::Resize($h,$owner,900,600)){throw 'Owned native resize failed.'}
    try{
        Wait-For -Milliseconds 4500 -Failure 'Portrait renderer did not settle after resize.' -Condition {
            $v=Find-Video $h $owner;(Test-PortraitFit $v) -and $v.Host.Width -lt 890
        }
    }catch{
        $diag=[ordered]@{ParentBounds=[PrismVisualQa.Win]::Bounds($h,$owner);ParentVisible=[PrismVisualQa.Win]::VisibleStyle($h,$owner);
            Direct=@([PrismVisualQa.Win]::Children($h,$owner,$true)|Select-Object Id,ClassName,X,Y,Width,Height,VisibleStyle,Style);
            Descendants=@([PrismVisualQa.Win]::Children($h,$owner,$false)|Select-Object Id,ClassName,X,Y,Width,Height,VisibleStyle,Style)}
        $diag|ConvertTo-Json -Depth 6|Set-Content -LiteralPath (Join-Path $fixtures 'resize-failure.json') -Encoding utf8
        Write-Host ($diag|ConvertTo-Json -Depth 6 -Compress)
        throw
    }
    $phases+=Capture-Phase 'resized' $h $owner $seek
    # Use the test profile's existing offscreen fullscreen guard; no focus or global input.
    [PrismVisualQa.Win]::Key($h,$owner,122)
    Wait-For -Milliseconds 2000 -Failure 'Owned fullscreen did not establish borderless popup style.' -Condition {[PrismVisualQa.Win]::Popup($h,$owner)}
    Wait-For -Milliseconds 2000 -Failure 'Fullscreen portrait geometry did not settle.' -Condition {
        $v=Find-Video $h $owner;(Test-PortraitFit $v) -and $v.Host.Width -gt 900
    }
    $phases+=Capture-Phase 'fullscreen' $h $owner $seek
    [PrismVisualQa.Win]::Key($h,$owner,27)
    Wait-For -Milliseconds 2000 -Failure 'Escape did not leave fullscreen.' -Condition {-not[PrismVisualQa.Win]::Popup($h,$owner)}
    Wait-For -Milliseconds 4500 -Failure 'Owned portrait renderer failed to restore exact centered/aspect native output.' -Condition {$v=Find-Video $h $owner;(Test-PortraitFit $v) -and $v.Host.Width -lt 890}
    $phases+=Capture-Phase 'fullscreen-restored' $h $owner $seek
    # SW_SHOWMINNOACTIVE and SW_SHOWNOACTIVATE only; don't invoke SW_RESTORE,
    # activate the fixture, or switch desktops. If Windows doesn't restore
    # this parked process without activation, report a fixture limitation.
    $null=[PrismVisualQa.Win]::Minimize($h,$owner)
    try{
        Wait-For -Milliseconds 1200 -Failure 'Hidden parked native minimize unavailable.' -Condition {[PrismVisualQa.Win]::Minimized($h,$owner)}
        $null=[PrismVisualQa.Win]::Restore($h,$owner)
        Wait-For -Milliseconds 1200 -Failure 'Nonactivating native restore unavailable.' -Condition {-not[PrismVisualQa.Win]::Minimized($h,$owner)}
        $null=[PrismVisualQa.Win]::Park($h,$owner)
        Wait-For -Milliseconds 4500 -Failure 'Portrait did not resume centered/aspect renderer after nonactivating restore.' -Condition {$v=Find-Video $h $owner;(Test-PortraitFit $v) -and $v.Host.Width -lt 890}
        $phases+=Capture-Phase 'minimize-restored' $h $owner $seek
        $minimizeNote='Native nonactivating minimize/restore and renderer capture completed.'
    }catch{$minimizeNote='Offscreen nonactivating minimize/restore fixture limitation: '+$_.Exception.Message}
    if(-not [PrismVisualQa.Win]::Close($h,$owner) -or -not $p.WaitForExit(10000)){throw 'Owned synthetic test process did not close normally.'}
    if($p.ExitCode -ne 0){throw "Prism test process exit $($p.ExitCode)."}
    $normalExit=$true
}finally{
    if(-not $p.HasExited){if($h -ne [IntPtr]::Zero){$null=[PrismVisualQa.Win]::Close($h,[uint32]$p.Id)}
        if(-not$p.WaitForExit(2000)){$p.Kill();$null=$p.WaitForExit(5000)}}
    $p.Dispose()
}
if((Get-FileHash -LiteralPath $exe.FullName).Hash -ne $exeHash){throw 'Exact executable changed during QA.'}
# A forced-paint capture can verify native paint output but cannot prove a
# compositor actually displayed the whole freshly painted surface. The live
# DC is accepted as evidence only when its center recognizes our original
# portrait. Never call a desktop or screen DC, move the cursor, or activate.
$badHost=@($phases|Where-Object {$_.HostClass -ne 'PrismVideoMatte' -or -not $_.ClipChildren})
$hostPaints=@($phases|ForEach-Object {$_.Matte}|Where-Object {$_.Method -eq 'WM_PRINTCLIENT' -and $_.ApiSucceeded -and $_.LeftRGB -ne '255,0,255' -and $_.RightRGB -ne '255,0,255'})
$hostNonBlack=@($hostPaints|Where-Object {-not $_.BothBlack})
$actualVideoEvidence=@($phases|ForEach-Object {$_.Matte}|Where-Object {$_.Method -eq 'LiveDC' -and $_.CenterMatchesPortrait})
$compositedVideo=@($phases|ForEach-Object {$_.Matte}|Where-Object {$_.Method -eq 'PrintWindow' -and $_.CenterMatchesPortrait})
$compositedNonBlack=@($compositedVideo|Where-Object {-not $_.BothBlack})
$restoredVideo=@($phases|Where-Object Phase -EQ 'minimize-restored'|ForEach-Object {$_.Matte}|Where-Object {$_.Method -eq 'PrintWindow' -and $_.CenterMatchesPortrait})
$paintRails=@($phases|ForEach-Object {$_.Rails}|Where-Object {$_.RecognizedPalette -and $_.Method -ne 'LiveDC'})
$badPaintRails=@($paintRails|Where-Object {-not $_.CleanOneBoundary})
# On a parked/offscreen HWND, GetDC can return a cached previous forced
# PrintWindow surface. Detect that *only* by whole-BMP SHA equality with
# a prior recognized forced render, never by merely seeing a stale rail.
$priorPaintHashes=@{};$cachedLive=@();$liveRails=@()
foreach($phaseRecord in $phases){
    foreach($railRecord in $phaseRecord.Rails){
        if(-not $railRecord.RecognizedPalette){continue}
        $captureHash=(Get-FileHash -LiteralPath (Join-Path $fixtures $railRecord.Capture)).Hash
        $railRecord|Add-Member -NotePropertyName CaptureSha256 -NotePropertyValue $captureHash -Force
        if($railRecord.Method -eq 'LiveDC'){
            if($priorPaintHashes.ContainsKey($captureHash) -and -not $railRecord.CleanOneBoundary -and [Math]::Abs($railRecord.ExpectedFraction-$priorPaintHashes[$captureHash].ExpectedFraction) -gt 0.02){
                $railRecord|Add-Member -NotePropertyName ProviderClassification -NotePropertyValue 'Byte-identical prior forced paint; live display unavailable' -Force
                $railRecord|Add-Member -NotePropertyName CachedPriorForcedPaint -NotePropertyValue $priorPaintHashes[$captureHash] -Force
                $cachedLive+=$railRecord
            }else{
                $railRecord|Add-Member -NotePropertyName ProviderClassification -NotePropertyValue 'Recognized independent owned window DC' -Force
                $liveRails+=$railRecord
            }
        }elseif($railRecord.Method -eq 'PrintWindow' -or $railRecord.Method -eq 'WM_PRINTCLIENT'){
            $priorPaintHashes[$captureHash]=[pscustomobject]@{Capture=$railRecord.Capture;ExpectedFraction=$railRecord.ExpectedFraction}
        }
    }
}
$naturalRecognized=@($liveRailSequence|Where-Object RecognizedPalette)
$naturalBad=@($naturalRecognized|Where-Object {-not $_.CleanOneBoundary})
$badLiveRails=@($liveRails|Where-Object {-not $_.CleanOneBoundary})
$report=[ordered]@{
    Executable=$exe.FullName;ExecutableSha256=$exeHash;PEVersion=$exe.VersionInfo.FileVersion;FixtureDirectory=$fixtures
    PortraitSha256=$portraitHash;PortraitDimensions='54x96, 36s, 10fps, no audio';SystemWindowFrameRGB=[PrismVisualQa.Win]::SystemFrameColor()
    NaturalPlaybackUpdateRegions=$updates;NaturalLiveRailSequence=$liveRailSequence;Phases=$phases;MinimizeRestore=$minimizeNote;CleanProcessExit=$normalExit
    Summary=[ordered]@{HostClassFailures=$badHost.Count;ActualHostPaintSamples=$hostPaints.Count;NonBlackHostPaints=$hostNonBlack.Count;ActualLiveVideoEvidence=$actualVideoEvidence.Count;
        ActualCompositedPortraitSamples=$compositedVideo.Count;NonBlackCompositedMatteSamples=$compositedNonBlack.Count;ActualRestoredPortraitSamples=$restoredVideo.Count;
        NativeForcedPaintRailSamples=$paintRails.Count;BadForcedPaintRailSamples=$badPaintRails.Count;ActualNoncachedLiveRailSamples=$liveRails.Count;BadNoncachedLiveRailSamples=$badLiveRails.Count;CachedPriorForcedPaintLiveSamples=$cachedLive.Count;NaturalRecognizedLiveRailSamples=$naturalRecognized.Count;NaturalBadLiveRails=$naturalBad.Count}
    Limitation='PrintWindow/WM_PRINTCLIENT trigger actual native paint but can mask stale on-screen damage. Offscreen LiveDC byte-identical to prior forced paint is explicitly classified as cached, not live evidence. Otherwise any recognized bad rail fails. No live desktop capture; no claim of actual displayed video without recognized synthetic center. Dirty regions sampled without repaint.'
}
$report|ConvertTo-Json -Depth 9|Set-Content -LiteralPath (Join-Path $fixtures 'visual-artifacts-report.json') -Encoding utf8
$report|ConvertTo-Json -Depth 9
if($ExpectFixed){
    if($badHost.Count -gt 0){throw 'Candidate matte class/style did not match dedicated black host.'}
    if($hostNonBlack.Count -gt 0){throw 'Candidate actual backing paint nonblack.'}
    if($compositedVideo.Count -eq 0 -or $restoredVideo.Count -eq 0 -or $compositedNonBlack.Count -gt 0){throw 'Candidate compositor-owned PrintWindow portrait evidence after restore missing or matte nonblack.'}
    if($paintRails.Count -eq 0 -or $badPaintRails.Count -gt 0 -or $badLiveRails.Count -gt 0 -or $naturalBad.Count -gt 0){throw 'Candidate rail actual native pixel assertion failed.'}
    if($updates.ObservedNonempty -gt 0 -and $updates.Full -eq 0){throw 'Candidate natural playback had pending invalidations but none covered whole trackbar.'}
}
