[CmdletBinding()]
param([Parameter(Mandatory=$true)][string]$Directory,[switch]$IncludeMusicFixtures)
$ErrorActionPreference='Stop'
# Standard generator creates a fresh, empty regular synthetic fixture directory.
$root=if($IncludeMusicFixtures){[string](& (Join-Path $PSScriptRoot 'New-PrismMusicFixtures.ps1') -Directory $Directory -IncludeStandardFixtures)}else{[string](& (Join-Path $PSScriptRoot 'New-PrismFixtures.ps1') -Directory $Directory)}
if(-not ('PrismAdvancedFixtures.Writer' -as [type])){
Add-Type -TypeDefinition @'
using System;
using System.IO;
using System.Text;
namespace PrismAdvancedFixtures {
    public static class Writer{
        private static void Four(BinaryWriter w,string s){if(s.Length!=4)throw new ArgumentException();w.Write(Encoding.ASCII.GetBytes(s));}
        private static long Chunk(BinaryWriter w,string id){Four(w,id);long p=w.BaseStream.Position;w.Write(0u);return p;}
        private static void End(BinaryWriter w,long p){long end=w.BaseStream.Position,len=end-p-4;if(len<0||len>UInt32.MaxValue)throw new InvalidDataException();w.BaseStream.Position=p;w.Write((uint)len);w.BaseStream.Position=end;if((len&1)!=0)w.Write((byte)0);}
        private static long List(BinaryWriter w,string type){long p=Chunk(w,"LIST");Four(w,type);return p;}
        private static BinaryWriter Create(string p){return new BinaryWriter(new FileStream(p,FileMode.CreateNew,FileAccess.Write,FileShare.None));}
        private static void BitmapInfo(BinaryWriter w,int width,int height,int size){w.Write(40u);w.Write(width);w.Write(height);w.Write((ushort)1);w.Write((ushort)24);w.Write(0u);w.Write((uint)size);w.Write(0);w.Write(0);w.Write(0u);w.Write(0u);}
        private static void Pattern(byte[] pixels,int width,int height,int stride,int frame){
            // Distinct center RGB throughout each 12-second region, with a
            // small original geometric moving pattern confined to the edges.
            int region=Math.Min(2,frame/120);
            byte[] red={36,164,218},green={186,74,128},blue={72,218,36};
            int moving=(frame/2)%(width-12);
            for(int y=0;y<height;y++)for(int x=0;x<width;x++){
                bool corner=(y<8&&x<8)||(y>=height-8&&x>=width-8);
                bool square=y>=height-9&&x>=moving&&x<moving+10;
                int i=(height-1-y)*stride+x*3;
                pixels[i]=corner?(byte)248:square?(byte)30:blue[region];
                pixels[i+1]=corner?(byte)248:square?(byte)30:green[region];
                pixels[i+2]=corner?(byte)248:square?(byte)30:red[region];
            }
        }
        public static void Video(string p){
            const int width=96,height=54,fps=10,frames=360,stride=(width*3+3)&~3,size=stride*height;
            using(var w=Create(p)){
                long root=Chunk(w,"RIFF");Four(w,"AVI ");long hdrl=List(w,"hdrl");
                long avih=Chunk(w,"avih");w.Write((uint)(1000000/fps));w.Write((uint)(size*fps));
                w.Write(0u);w.Write(0x10u);w.Write((uint)frames);w.Write(0u);w.Write(1u);w.Write((uint)size);w.Write((uint)width);w.Write((uint)height);
                for(int i=0;i<4;i++)w.Write(0u);End(w,avih);
                long strl=List(w,"strl"),strh=Chunk(w,"strh");Four(w,"vids");Four(w,"DIB ");w.Write(0u);w.Write((ushort)0);w.Write((ushort)0);
                w.Write(0u);w.Write(1u);w.Write((uint)fps);w.Write(0u);w.Write((uint)frames);w.Write((uint)size);w.Write(UInt32.MaxValue);w.Write(0u);
                w.Write((short)0);w.Write((short)0);w.Write((short)width);w.Write((short)height);End(w,strh);
                long strf=Chunk(w,"strf");BitmapInfo(w,width,height,size);End(w,strf);End(w,strl);End(w,hdrl);
                long movi=List(w,"movi"),moviType=movi+4;uint[] offsets=new uint[frames];byte[] pixels=new byte[size];
                for(int f=0;f<frames;f++){offsets[f]=(uint)(w.BaseStream.Position-moviType);long data=Chunk(w,"00db");Pattern(pixels,width,height,stride,f);w.Write(pixels);End(w,data);}
                End(w,movi);long idx=Chunk(w,"idx1");foreach(uint offset in offsets){Four(w,"00db");w.Write(0x10u);w.Write(offset);w.Write((uint)size);}End(w,idx);End(w,root);
            }
        }
        public static void Silence(string p){
            const int rate=16000,sec=36,align=2,n=rate*sec*align;
            using(var w=Create(p)){Four(w,"RIFF");w.Write((uint)(36+n));Four(w,"WAVE");Four(w,"fmt ");w.Write(16u);w.Write((ushort)1);w.Write((ushort)1);
                w.Write((uint)rate);w.Write((uint)(rate*align));w.Write((ushort)align);w.Write((ushort)16);Four(w,"data");w.Write((uint)n);w.Write(new byte[n]);}
        }
    }
}
'@
}
[PrismAdvancedFixtures.Writer]::Video((Join-Path $root 'long-geometric.avi'))
[PrismAdvancedFixtures.Writer]::Silence((Join-Path $root 'long-silent.wav'))
$manifest=[ordered]@{
    Marker='Prism advanced synthetic fixtures v1';DurationSeconds=36;VideoWidth=96;VideoHeight=54;VideoFps=10
    CenterColors=@(@{Start=0;End=12;RGB=@(36,186,72)},@{Start=12;End=24;RGB=@(164,74,218)},@{Start=24;End=36;RGB=@(218,128,36)})
    VideoSha256=(Get-FileHash -LiteralPath (Join-Path $root 'long-geometric.avi')).Hash
    AudioSha256=(Get-FileHash -LiteralPath (Join-Path $root 'long-silent.wav')).Hash
    Note='Original color fields and geometric marks, all-zero PCM. No external files or actual music.'
}
$manifest|ConvertTo-Json -Depth 5|Set-Content -LiteralPath (Join-Path $root 'advanced-fixtures.json') -Encoding utf8
[IO.File]::WriteAllText((Join-Path $root '.prism-advanced-fixtures'),'prism-advanced-synthetic-v1',[Text.UTF8Encoding]::new($false))
Write-Output $root

