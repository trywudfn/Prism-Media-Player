[CmdletBinding()]
param([Parameter(Mandatory=$true)][string]$Directory)
$ErrorActionPreference = 'Stop'
$root = [IO.Path]::GetFullPath($Directory)
if ([IO.Path]::GetPathRoot($root).TrimEnd('\') -eq $root.TrimEnd('\')) { throw 'Refusing a drive root.' }
if (Test-Path -LiteralPath $root) {
    $existing = Get-Item -LiteralPath $root -Force
    if (-not $existing.PSIsContainer -or ($existing.Attributes -band [IO.FileAttributes]::ReparsePoint)) {
        throw 'Fixture directory must be a regular directory.'
    }
    if (@(Get-ChildItem -LiteralPath $root -Force).Count -ne 0) { throw 'Fixture directory must be empty.' }
} else { $null = New-Item -ItemType Directory -Path $root }
# Entirely original geometric images, zero-PCM silence, and test text.
if (-not ('PrismFixtures.Writer' -as [type])) {
Add-Type -TypeDefinition @'
using System;
using System.IO;
using System.Text;
namespace PrismFixtures {
    public static class Writer {
        private static void Four(BinaryWriter w, string s) {
            if (s.Length != 4) throw new ArgumentException("Expected FourCC");
            w.Write(Encoding.ASCII.GetBytes(s));
        }
        private static long Chunk(BinaryWriter w, string id) {
            Four(w,id); long p=w.BaseStream.Position; w.Write(0u); return p;
        }
        private static void End(BinaryWriter w,long p) {
            long end=w.BaseStream.Position, len=end-p-4;
            if(len<0||len>UInt32.MaxValue) throw new InvalidDataException();
            w.BaseStream.Position=p; w.Write((uint)len); w.BaseStream.Position=end;
            if ((len & 1)!=0) w.Write((byte)0);
        }
        private static long List(BinaryWriter w,string type) {
            long p=Chunk(w,"LIST"); Four(w,type); return p;
        }
        private static BinaryWriter Create(string p) {
            return new BinaryWriter(new FileStream(p,FileMode.CreateNew,FileAccess.Write,FileShare.None));
        }
        public static void Wave(string p) {
            const int sampleRate=16000, seconds=5, blockAlign=2, dataSize=sampleRate*seconds*blockAlign;
            using(var w=Create(p)) {
                long root=Chunk(w,"RIFF"); Four(w,"WAVE");
                long fmt=Chunk(w,"fmt ");
                w.Write((ushort)1); w.Write((ushort)1); w.Write((uint)sampleRate);
                w.Write((uint)(sampleRate*blockAlign)); w.Write((ushort)blockAlign); w.Write((ushort)16); End(w,fmt);
                long data=Chunk(w,"data"); w.Write(new byte[dataSize]); End(w,data); End(w,root);
            }
        }
        private static void BitmapInfo(BinaryWriter w,int width,int height,int size) {
            w.Write(40u); w.Write(width); w.Write(height); w.Write((ushort)1); w.Write((ushort)24);
            w.Write(0u); w.Write((uint)size); w.Write(0); w.Write(0); w.Write(0u); w.Write(0u);
        }
        private static void Pattern(byte[] pixels,int width,int height,int stride,int frame) {
            for(int y=0;y<height;y++) for(int x=0;x<width;x++) {
                int cx=(frame*5+12)%Math.Max(1,width-52), cy=height/3;
                bool panel=x>cx && x<cx+42 && y>cy && y<cy+42;
                bool checker=((x/32+y/32)&1)==0;
                int i=(height-1-y)*stride+x*3;
                pixels[i]=(byte)(panel?220:checker?70:40);
                pixels[i+1]=(byte)(panel?192:checker?45:28);
                pixels[i+2]=(byte)(panel?40:checker?92:55);
            }
        }
        public static void Bitmap(string p) {
            const int width=320,height=180,stride=(width*3+3)&~3,size=stride*height;
            using(var w=Create(p)) {
                w.Write((ushort)0x4d42); w.Write((uint)(54+size)); w.Write(0u); w.Write(54u);
                BitmapInfo(w,width,height,size);
                byte[] pixels=new byte[size]; Pattern(pixels,width,height,stride,8); w.Write(pixels);
            }
        }
        public static void Avi(string p) {
            const int width=320,height=180,fps=12,frames=48,stride=(width*3+3)&~3,size=stride*height;
            using(var w=Create(p)) {
                long root=Chunk(w,"RIFF"); Four(w,"AVI ");
                long hdrl=List(w,"hdrl");
                long avih=Chunk(w,"avih");
                w.Write((uint)(1000000/fps)); w.Write((uint)(size*fps));
                w.Write(0u); w.Write(0x10u); w.Write((uint)frames); w.Write(0u);
                w.Write(1u); w.Write((uint)size); w.Write((uint)width); w.Write((uint)height);
                for(int i=0;i<4;i++) w.Write(0u);
                End(w,avih);
                long strl=List(w,"strl");
                long strh=Chunk(w,"strh");
                Four(w,"vids"); Four(w,"DIB "); w.Write(0u); w.Write((ushort)0); w.Write((ushort)0);
                w.Write(0u); w.Write(1u); w.Write((uint)fps); w.Write(0u); w.Write((uint)frames);
                w.Write((uint)size); w.Write(UInt32.MaxValue); w.Write(0u);
                w.Write((short)0); w.Write((short)0); w.Write((short)width); w.Write((short)height);
                End(w,strh);
                long strf=Chunk(w,"strf"); BitmapInfo(w,width,height,size); End(w,strf);
                End(w,strl); End(w,hdrl);
                long movi=List(w,"movi"); long moviType=movi+4;
                uint[] offsets=new uint[frames]; byte[] pixels=new byte[size];
                for(int f=0;f<frames;f++) {
                    offsets[f]=(uint)(w.BaseStream.Position-moviType);
                    long data=Chunk(w,"00db"); Pattern(pixels,width,height,stride,f); w.Write(pixels); End(w,data);
                }
                End(w,movi);
                long idx=Chunk(w,"idx1");
                foreach(uint offset in offsets) { Four(w,"00db"); w.Write(0x10u); w.Write(offset); w.Write((uint)size); }
                End(w,idx); End(w,root);
            }
        }
    }
}
'@
}
[PrismFixtures.Writer]::Wave((Join-Path $root 'silent.wav'))
[PrismFixtures.Writer]::Avi((Join-Path $root 'geometric.avi'))
[PrismFixtures.Writer]::Bitmap((Join-Path $root 'geometric.bmp'))
$utf8 = [Text.UTF8Encoding]::new($false)
[IO.File]::WriteAllText((Join-Path $root 'geometric.srt'), ("1" + [Environment]::NewLine + "00:00:00,500 --> 00:00:03,500" + [Environment]::NewLine + "Prism geometric test" + [Environment]::NewLine + [Environment]::NewLine), $utf8)
[IO.File]::WriteAllText((Join-Path $root 'local.m3u'), (("#EXTM3U","silent.wav","geometric.avi","") -join [Environment]::NewLine), $utf8)
[IO.File]::WriteAllText((Join-Path $root '.prism-synthetic-fixtures'), 'prism-offline-test-fixtures-v1', $utf8)
Write-Output $root

