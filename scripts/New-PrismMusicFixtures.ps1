[CmdletBinding()]
param(
    [Parameter(Mandatory=$true)][string]$Directory,
    [switch]$IncludeStandardFixtures
)
$ErrorActionPreference='Stop'
$root=[IO.Path]::GetFullPath($Directory)
if([IO.Path]::GetPathRoot($root).TrimEnd('\') -eq $root.TrimEnd('\')){throw 'Refusing a drive root.'}
if(Test-Path -LiteralPath $root){
    $item=Get-Item -LiteralPath $root -Force
    if(-not $item.PSIsContainer -or ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) -or @(Get-ChildItem -LiteralPath $root -Force).Count -ne 0){throw 'Fixture directory must be an empty regular directory.'}
}
if($IncludeStandardFixtures){
    $root=[string](& (Join-Path $PSScriptRoot 'New-PrismFixtures.ps1') -Directory $root)
} elseif(-not (Test-Path -LiteralPath $root)){$null=New-Item -ItemType Directory -Path $root}
# Every audio frame originates in exact zero PCM. No user media or outside audio is opened.
if(-not ('PrismMusicFixtures.Writer' -as [type])){
Add-Type -TypeDefinition @'
using System;
using System.IO;
using System.Text;
using System.Collections.Generic;
namespace PrismMusicFixtures {
    public static class Writer {
        private const string Title="Prism Silent Fixture", Artist="Prism QA Artist", Album="Prism QA Album", Genre="Prism QA Genre";
        private static readonly Encoding Utf8=new UTF8Encoding(false);
        private static BinaryWriter Create(string p){return new BinaryWriter(new FileStream(p,FileMode.CreateNew,FileAccess.Write,FileShare.None));}
        private static void Four(BinaryWriter w,string s){if(s.Length!=4)throw new ArgumentException();w.Write(Encoding.ASCII.GetBytes(s));}
        private static void Big(BinaryWriter w,uint v){w.Write((byte)(v>>24));w.Write((byte)(v>>16));w.Write((byte)(v>>8));w.Write((byte)v);}
        private static void Synch(BinaryWriter w,int v){if(v<0||v>=0x10000000)throw new ArgumentOutOfRangeException();w.Write((byte)((v>>21)&127));w.Write((byte)((v>>14)&127));w.Write((byte)((v>>7)&127));w.Write((byte)(v&127));}
        private static byte[] ReadSmall(string file){var i=new FileInfo(file);if(i.Length<1||i.Length>4*1024*1024)throw new InvalidDataException("Synthetic input size out of range");return File.ReadAllBytes(file);}
        private static byte[] Buffer(Action<BinaryWriter> write){
            using(var m=new MemoryStream()){using(var w=new BinaryWriter(m,Encoding.UTF8,true)){write(w);}return m.ToArray();}
        }
        public static void Wave(string p){
            const int rate=44100,sec=5,alignment=2,n=rate*sec*alignment;
            using(var w=Create(p)){
                Four(w,"RIFF"); w.Write((uint)(36+n)); Four(w,"WAVE"); Four(w,"fmt "); w.Write(16u);
                w.Write((ushort)1); w.Write((ushort)1); w.Write((uint)rate); w.Write((uint)(rate*alignment));
                w.Write((ushort)alignment);w.Write((ushort)16);Four(w,"data");w.Write((uint)n);w.Write(new byte[n]);
            }
        }
        private static uint Crc(byte[] a,byte[] b){
            uint crc=0xffffffff;
            foreach(byte[] part in new[]{a,b})foreach(byte x in part){crc^=x;for(int j=0;j<8;j++)crc=(crc&1)!=0?(crc>>1)^0xedb88320u:crc>>1;}
            return crc^0xffffffff;
        }
        private static void PngChunk(BinaryWriter w,string type,byte[] bytes){byte[] t=Encoding.ASCII.GetBytes(type);Big(w,(uint)bytes.Length);w.Write(t);w.Write(bytes);Big(w,Crc(t,bytes));}
        public static void Cover(string p){
            const int size=96,stride=size*3+1;
            byte[] raw=new byte[size*stride];
            for(int y=0;y<size;y++)for(int x=0;x<size;x++){
                int dx=x-48,dy=y-48;
                bool rhombus=Math.Abs(dx)+Math.Abs(dy)<29;
                bool stripe=x/8%2==0;
                int at=y*stride+1+x*3;
                raw[at]=(byte)(rhombus?42:stripe?27:16);
                raw[at+1]=(byte)(rhombus?199:stripe?46:32);
                raw[at+2]=(byte)(rhombus?230:stripe?69:56);
            }
            // One RFC1950 stored deflate block; no external image libraries.
            byte[] zlib=Buffer(w=>{
                w.Write((byte)0x78);w.Write((byte)0x01);w.Write((byte)1);
                ushort len=(ushort)raw.Length;w.Write(len);w.Write((ushort)(len^0xffff));w.Write(raw);
                uint a=1,b=0;foreach(byte v in raw){a=(a+v)%65521;b=(b+a)%65521;}Big(w,(b<<16)|a);
            });
            using(var w=Create(p)){
                w.Write(new byte[]{137,80,78,71,13,10,26,10});
                PngChunk(w,"IHDR",Buffer(h=>{Big(h,size);Big(h,size);h.Write(new byte[]{8,2,0,0,0});}));
                PngChunk(w,"IDAT",zlib);PngChunk(w,"IEND",new byte[0]);
            }
        }
        private static byte[] TextFrame(string s){return Buffer(w=>{w.Write((byte)0);w.Write(Encoding.ASCII.GetBytes(s));});}
        private static void IdFrame(BinaryWriter w,string kind,byte[] bytes){Four(w,kind);Big(w,(uint)bytes.Length);w.Write((ushort)0);w.Write(bytes);}
        public static void MP3(string source,string cover,string dest){
            byte[] audio=ReadSmall(source), art=ReadSmall(cover);
            int start=0,end=audio.Length;
            if(audio.Length>=10&&audio[0]==73&&audio[1]==68&&audio[2]==51){
                int n=0;for(int i=6;i<10;i++){if((audio[i]&0x80)!=0)throw new InvalidDataException("Bad source ID3");n=(n<<7)|audio[i];}
                start=10+n+((audio[3]==4&&(audio[5]&16)!=0)?10:0);
            }
            if(end-start>=128&&audio[end-128]==84&&audio[end-127]==65&&audio[end-126]==71)end-=128;
            if(start<0||end-start<4||audio[start]!=255||(audio[start+1]&0xe0)!=0xe0||(audio[start+1]&6)!=2)throw new InvalidDataException("Not encoded MPEG Layer III frames");
            byte[] tag=Buffer(w=>{
                IdFrame(w,"TIT2",TextFrame(Title));IdFrame(w,"TPE1",TextFrame(Artist));IdFrame(w,"TALB",TextFrame(Album));IdFrame(w,"TCON",TextFrame(Genre));
                IdFrame(w,"APIC",Buffer(a=>{a.Write((byte)0);a.Write(Encoding.ASCII.GetBytes("image/png"));a.Write((byte)0);a.Write((byte)3);a.Write((byte)0);a.Write(art);}));
            });
            using(var w=Create(dest)){w.Write(new byte[]{73,68,51,3,0,0});Synch(w,tag.Length);w.Write(tag);w.Write(audio,start,end-start);}
        }
        private static void FlacBlock(BinaryWriter w,int type,bool last,byte[] bytes){
            if(bytes.Length>=0x1000000||type<0||type>126)throw new InvalidDataException();
            w.Write((byte)(type|(last?128:0)));w.Write((byte)(bytes.Length>>16));w.Write((byte)(bytes.Length>>8));w.Write((byte)bytes.Length);w.Write(bytes);
        }
        // VLC's raw FLAC mux can leave STREAMINFO's total sample count zero.
        // Count only CRC-verified, fixed-strategy mono 16-bit constant-zero frames from
        // this encoder fixture. No guesses based on wall time or requested duration.
        private static int FrameCrc(byte[] bytes,int from,int end,int bits,int poly){
            int crc=0,mask=(1<<bits)-1;
            for(int i=from;i<end;i++){crc^=bytes[i]<<(bits-8);for(int j=0;j<8;j++)crc=((crc&(1<<(bits-1)))!=0?((crc<<1)^poly):crc<<1)&mask;}
            return crc;
        }
        private static long CountSilentFrames(byte[] a,int pos){
            long total=0;int frame=0;
            while(pos<a.Length){
                int start=pos;
                if(pos+11>a.Length||a[pos++]!=255||a[pos++]!=248)throw new InvalidDataException("Unexpected fixed FLAC frame header");
                int v=a[pos++],code=v>>4;
                if((v&15)!=9||a[pos++]!=8||frame>127||a[pos++]!=frame++)throw new InvalidDataException("Unexpected mono 44.1kHz frame");
                int count;
                if(code==1)count=192;
                else if(code>=2&&code<=5)count=576<<(code-2);
                else if(code==6){if(pos>=a.Length)throw new InvalidDataException();count=a[pos++]+1;}
                else if(code==7){if(pos+2>a.Length)throw new InvalidDataException();count=(a[pos]<<8)+a[pos+1]+1;pos+=2;}
                else if(code>=8)count=256<<(code-8);else throw new InvalidDataException();
                if(pos+6>a.Length||FrameCrc(a,start,pos,8,7)!=a[pos])throw new InvalidDataException("FLAC frame header CRC mismatch");pos++;
                if(a[pos++]!=0||a[pos++]!=0||a[pos++]!=0)throw new InvalidDataException("FLAC fixture is not encoded constant-zero PCM");
                if(FrameCrc(a,start,pos,16,0x8005)!=((a[pos]<<8)|a[pos+1]))throw new InvalidDataException("FLAC frame CRC mismatch");pos+=2;
                total+=count;
            }
            if(total<4*44100||total>6*44100)throw new InvalidDataException("Synthetic sample count out of range");
            return total;
        }
        public static void FLAC(string source,string cover,string dest){
            byte[] audio=ReadSmall(source),art=ReadSmall(cover);
            if(audio.Length<42||audio[0]!=102||audio[1]!=76||audio[2]!=97||audio[3]!=67)throw new InvalidDataException("Not FLAC");
            int offset=4;bool last=false;
            var blocks=new List<KeyValuePair<int,byte[]>>();
            while(!last){
                if(offset+4>audio.Length)throw new InvalidDataException("Truncated FLAC metadata");
                int kind=audio[offset]&127;last=(audio[offset]&128)!=0;
                int len=(audio[offset+1]<<16)|(audio[offset+2]<<8)|audio[offset+3];offset+=4;
                if(kind==127||len>audio.Length-offset)throw new InvalidDataException("Invalid FLAC metadata");
                if(blocks.Count==0&&(kind!=0||len!=34))throw new InvalidDataException("Missing STREAMINFO");
                if(kind!=4&&kind!=6){byte[] block=new byte[len];Array.Copy(audio,offset,block,0,len);blocks.Add(new KeyValuePair<int,byte[]>(kind,block));}
                offset+=len;
            }
            if(audio.Length-offset<2||audio[offset]!=255||(audio[offset+1]&0xfc)!=0xf8)throw new InvalidDataException("No encoded FLAC frame sync");
            long samples=CountSilentFrames(audio,offset);
            byte[] stream=blocks[0].Value;
            stream[13]=(byte)((stream[13]&240)|(int)((samples>>32)&15));
            stream[14]=(byte)(samples>>24);stream[15]=(byte)(samples>>16);stream[16]=(byte)(samples>>8);stream[17]=(byte)samples;
            byte[] comments=Buffer(w=>{
                byte[] vendor=Utf8.GetBytes("Prism synthetic QA");w.Write((uint)vendor.Length);w.Write(vendor);w.Write(4u);
                foreach(string s in new[]{"TITLE="+Title,"ARTIST="+Artist,"ALBUM="+Album,"GENRE="+Genre}){byte[] b=Utf8.GetBytes(s);w.Write((uint)b.Length);w.Write(b);}
            });
            byte[] picture=Buffer(w=>{
                Big(w,3);byte[] mime=Encoding.ASCII.GetBytes("image/png");Big(w,(uint)mime.Length);w.Write(mime);
                Big(w,0);Big(w,96);Big(w,96);Big(w,24);Big(w,0);Big(w,(uint)art.Length);w.Write(art);
            });
            using(var w=Create(dest)){
                Four(w,"fLaC");foreach(var pair in blocks)FlacBlock(w,pair.Key,false,pair.Value);
                FlacBlock(w,4,false,comments);FlacBlock(w,6,true,picture);w.Write(audio,offset,audio.Length-offset);
            }
        }
    }
}
'@
}
$source=Join-Path $root 'source-silence.wav'
$cover=Join-Path $root 'cover.png'
[PrismMusicFixtures.Writer]::Wave($source)
[PrismMusicFixtures.Writer]::Cover($cover)
$vlc='C:\Program Files\VideoLAN\VLC\vlc.exe'
if(-not(Test-Path -LiteralPath $vlc -PathType Leaf)){throw 'Installed official VLC is required for synthetic encoding.'}
function Encode-Silence([string]$codec,[string]$mux,[string]$name){
    if($name -notmatch '^[a-z0-9.-]+$'){throw 'Invalid synthetic output name'}
    $output=Join-Path $root $name
    if(Test-Path -LiteralPath $output){throw 'Synthetic output already exists.'}
    $settings=[Diagnostics.ProcessStartInfo]::new()
    $settings.FileName=$vlc;$settings.UseShellExecute=$false;$settings.CreateNoWindow=$true
    $settings.WindowStyle='Hidden';$settings.WorkingDirectory=$root
    $sout='#transcode{acodec='+$codec+',ab=64,channels=1,samplerate=44100}:std{access=file,mux='+$mux+',dst='+$name+'}'
    foreach($a in @('--ignore-config','--no-one-instance','--no-metadata-network-access','--no-media-library','--intf','dummy','--no-video','--play-and-exit','--sout',$sout,$source)){
        $settings.ArgumentList.Add($a)
    }
    $process=[Diagnostics.Process]::Start($settings)
    try{
        if(-not $process.WaitForExit(20000)){
            # Only the isolated encoder we just launched.
            $process.Kill();$null=$process.WaitForExit(5000);throw "Synthetic encoder timed out for $codec."
        }
        if($process.ExitCode -ne 0 -or -not(Test-Path -LiteralPath $output -PathType Leaf) -or (Get-Item -LiteralPath $output).Length -lt 100){
            throw "Could not encode synthetic silence: $codec."
        }
    }finally{$process.Dispose()}
    $output
}
$mp3=Encode-Silence -codec 'mp3' -mux 'raw' -name 'raw-silent.mp3'
$flac=Encode-Silence -codec 'flac' -mux 'raw' -name 'raw-silent.flac'
$m4a=Encode-Silence -codec 'mp4a' -mux 'mp4' -name 'silent-aac.m4a'
[PrismMusicFixtures.Writer]::MP3($mp3,$cover,(Join-Path $root 'tagged-silent.mp3'))
[PrismMusicFixtures.Writer]::FLAC($flac,$cover,(Join-Path $root 'tagged-silent.flac'))
$mp4Bytes=[IO.File]::ReadAllBytes($m4a)
if($mp4Bytes.Length -lt 32 -or [Text.Encoding]::ASCII.GetString($mp4Bytes,4,4) -ne 'ftyp'){throw 'Synthetic M4A container missing.'}
$tags=[ordered]@{
    Title='Prism Silent Fixture';Artist='Prism QA Artist';Album='Prism QA Album';Genre='Prism QA Genre';CoverWidth=96;CoverHeight=96
    MP3='tagged-silent.mp3';FLAC='tagged-silent.flac';M4A='silent-aac.m4a';M4ATags='untagged, AAC container playback check'
    Description='Encoded from five seconds of zero PCM (encoder duration may be slightly shorter), original geometric cover. No protected audio, external media, or network.'
}
$tags|ConvertTo-Json|Set-Content -LiteralPath (Join-Path $root 'music-fixtures.json') -Encoding utf8
[IO.File]::WriteAllText((Join-Path $root '.prism-synthetic-music-fixtures'),'prism-offline-test-music-v1',[Text.UTF8Encoding]::new($false))
Write-Output $root

