[CmdletBinding()]
param([Parameter(Mandatory)][string]$Executable)
Set-StrictMode -Version Latest
$ErrorActionPreference='Stop'
$root=(Resolve-Path -LiteralPath (Join-Path $PSScriptRoot '..')).Path
$exe=(Resolve-Path -LiteralPath $Executable).Path
$ico=[IO.File]::ReadAllBytes((Join-Path $root 'assets\prism.ico'))
if ($ico.Length -lt 6 -or [BitConverter]::ToUInt16($ico,0) -ne 0 -or [BitConverter]::ToUInt16($ico,2) -ne 1) {throw 'Invalid source icon'}
$count=[BitConverter]::ToUInt16($ico,4)
if ($count -ne 10 -or 6+16*$count -gt $ico.Length) {throw 'Expected ten source icon frames'}
if (-not ('PrismBranding.Native' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.Runtime.InteropServices;
namespace PrismBranding {
    public static class Native {
        [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)]
        public static extern IntPtr LoadLibraryExW(string path,IntPtr file,uint flags);
        [DllImport("kernel32.dll",SetLastError=true)]
        public static extern bool FreeLibrary(IntPtr module);
        [DllImport("kernel32.dll",CharSet=CharSet.Unicode,SetLastError=true)]
        private static extern IntPtr FindResourceW(IntPtr module,IntPtr name,IntPtr type);
        [DllImport("kernel32.dll",SetLastError=true)]
        private static extern IntPtr LoadResource(IntPtr module,IntPtr resource);
        [DllImport("kernel32.dll",SetLastError=true)]
        private static extern IntPtr LockResource(IntPtr resource);
        [DllImport("kernel32.dll",SetLastError=true)]
        private static extern uint SizeofResource(IntPtr module,IntPtr resource);
        [DllImport("shell32.dll",CharSet=CharSet.Unicode,SetLastError=true)]
        public static extern uint ExtractIconExW(string file,int index,IntPtr[] large,IntPtr[] small,uint count);
        [DllImport("user32.dll",SetLastError=true)]
        public static extern bool DestroyIcon(IntPtr icon);
        public static byte[] Get(IntPtr module,int type,int id) {
            var info=FindResourceW(module,(IntPtr)id,(IntPtr)type);
            if(info==IntPtr.Zero) throw new InvalidOperationException("Missing resource: "+type+"/"+id);
            uint size=SizeofResource(module,info);
            if(size==0||size>4*1024*1024) throw new InvalidOperationException("Resource size out of range");
            var p=LockResource(LoadResource(module,info));
            if(p==IntPtr.Zero) throw new InvalidOperationException("Resource read failed");
            byte[] data=new byte[(int)size]; Marshal.Copy(p,data,0,data.Length); return data;
        }
    }
}
'@
}
$module=[PrismBranding.Native]::LoadLibraryExW($exe,[IntPtr]::Zero,0x22)
if ($module -eq [IntPtr]::Zero) {throw 'Could not open PE resource data'}
$frames=[Collections.Generic.List[int]]::new()
try {
    $group=[PrismBranding.Native]::Get($module,14,1)
    if ($group.Length -ne (6+14*$count) -or [BitConverter]::ToUInt16($group,4) -ne $count) {throw 'Embedded group icon count differs'}
    for($i=0;$i -lt $count;$i++) {
        $src=6+16*$i; $dst=6+14*$i
        for($k=0;$k -lt 12;$k++) {
            if ($ico[$src+$k] -ne $group[$dst+$k]) { throw "Icon frame $i metadata differs at $k" }
        }
        $bytes=[int][BitConverter]::ToUInt32($ico,$src+8)
        $offset=[int][BitConverter]::ToUInt32($ico,$src+12)
        if ($bytes -le 0 -or $offset -lt 6+16*$count -or $offset+$bytes -gt $ico.Length) {throw 'Invalid icon frame bounds'}
        $id=[int][BitConverter]::ToUInt16($group,$dst+12)
        $data=[PrismBranding.Native]::Get($module,3,$id)
        if($data.Length -ne $bytes){throw "Icon frame $i length differs"}
        $expected=[byte[]]::new($bytes);[Array]::Copy($ico,$offset,$expected,0,$bytes)
        if([Convert]::ToBase64String($data) -cne [Convert]::ToBase64String($expected)){throw "Icon frame $i data differs"}
        $frames.Add($(if($ico[$src] -eq 0){256}else{[int]$ico[$src]}))
    }
    $embedded=[PrismBranding.Native]::Get($module,24,1)
    [xml]$manifest=([Text.Encoding]::UTF8.GetString($embedded)).Trim([char]0)
    $identity=$manifest.SelectSingleNode("//*[local-name()='assemblyIdentity']")
    if(!$identity -or $identity.GetAttribute('name') -ne 'Prism.Player' -or $identity.GetAttribute('version') -ne '0.2.2.0'){throw 'Manifest version identity differs'}
    $dpi=$manifest.SelectSingleNode("//*[local-name()='dpiAwareness']")
    $execution=$manifest.SelectSingleNode("//*[local-name()='requestedExecutionLevel']")
    if(!$dpi -or $dpi.InnerText -ne 'System' -or !$execution -or $execution.GetAttribute('level') -ne 'asInvoker' -or $execution.GetAttribute('uiAccess') -ne 'false'){throw 'Manifest DPI or elevation settings differ'}
} finally {[PrismBranding.Native]::FreeLibrary($module)|Out-Null}
$large=[IntPtr[]]::new(1);$small=[IntPtr[]]::new(1)
try {
    $extracted=[PrismBranding.Native]::ExtractIconExW($exe,0,$large,$small,1)
    if($extracted -lt 1 -or $large[0] -eq [IntPtr]::Zero -or $small[0] -eq [IntPtr]::Zero){throw 'Windows shell icon extraction failed'}
} finally {
    foreach($h in @($large[0],$small[0])) {if($h -ne [IntPtr]::Zero){[PrismBranding.Native]::DestroyIcon($h)|Out-Null}}
}
$version=(Get-Item -LiteralPath $exe).VersionInfo
if($version.ProductName -cne 'Prism Player' -or $version.FileDescription -cne 'Prism Player' -or $version.FileVersion -cne '0.2.2.0' -or $version.ProductVersion -cne '0.2.2'){throw 'Prism version metadata differs'}
$pe=[IO.File]::ReadAllBytes($exe)
$p=[BitConverter]::ToInt32($pe,0x3c)
if($p -lt 0 -or $p+96 -gt $pe.Length -or [BitConverter]::ToUInt32($pe,$p) -ne 0x4550 -or [BitConverter]::ToUInt16($pe,$p+4) -ne 0x8664 -or [BitConverter]::ToUInt16($pe,$p+24+68) -ne 2){throw 'Expected x64 GUI native PE'}
[pscustomobject]@{
    Executable=$exe; Product=$version.ProductName; Version=$version.FileVersion;
    IconFrames=$frames.ToArray(); NativeShellIconExtracted=$true;
    DpiAwareness='System'; ExecutionLevel='asInvoker'; Sha256=(Get-FileHash -LiteralPath $exe -Algorithm SHA256).Hash
}|ConvertTo-Json

