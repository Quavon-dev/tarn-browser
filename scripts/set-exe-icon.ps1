# SPDX-FileCopyrightText: The Tarn contributors
# SPDX-License-Identifier: GPL-3.0-or-later

# Writes an .ico file into a Windows executable's icon resources: as group icon 1, which GPUI loads
# for the window and taskbar, and over every group icon the executable already has, which Explorer
# shows. With -Version it also replaces the version resource, whose description Task Manager shows
# as the program's name. scripts/package-windows.sh uses it on tarn.exe, CEF's launcher, which
# carries CEF's icon and calls itself "CEF Bootstrap Application".
param([string]$Exe, [string]$Icon, [string]$Version)
$ErrorActionPreference = 'Stop'

Add-Type -TypeDefinition @'
using System;
using System.Collections.Generic;
using System.ComponentModel;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using System.Text.RegularExpressions;

public static class TarnIcon {
    const int RtIcon = 3, RtGroupIcon = 14, RtVersion = 16, FirstIconId = 30001;
    const uint LoadAsDatafile = 2;
    delegate bool EnumName(IntPtr module, IntPtr type, IntPtr name, IntPtr param);
    delegate bool EnumLanguage(IntPtr module, IntPtr type, IntPtr name, ushort language, IntPtr param);
    [DllImport("kernel32", SetLastError = true, CharSet = CharSet.Unicode)] static extern IntPtr BeginUpdateResource(string file, bool deleteExisting);
    [DllImport("kernel32", SetLastError = true, CharSet = CharSet.Unicode)] static extern bool UpdateResource(IntPtr update, IntPtr type, IntPtr name, ushort language, byte[] data, uint size);
    [DllImport("kernel32", SetLastError = true)] static extern bool EndUpdateResource(IntPtr update, bool discard);
    [DllImport("kernel32", SetLastError = true, CharSet = CharSet.Unicode)] static extern IntPtr LoadLibraryEx(string file, IntPtr reserved, uint flags);
    [DllImport("kernel32", SetLastError = true)] static extern bool FreeLibrary(IntPtr module);
    [DllImport("kernel32", SetLastError = true, CharSet = CharSet.Unicode)] static extern bool EnumResourceNames(IntPtr module, IntPtr type, EnumName callback, IntPtr param);
    [DllImport("kernel32", SetLastError = true, CharSet = CharSet.Unicode)] static extern bool EnumResourceLanguages(IntPtr module, IntPtr type, IntPtr name, EnumLanguage callback, IntPtr param);
    [DllImport("kernel32", SetLastError = true, CharSet = CharSet.Unicode)] static extern IntPtr FindResourceEx(IntPtr module, IntPtr type, IntPtr name, ushort language);
    [DllImport("kernel32", SetLastError = true)] static extern IntPtr LoadResource(IntPtr module, IntPtr info);
    [DllImport("kernel32", SetLastError = true)] static extern IntPtr LockResource(IntPtr data);
    [DllImport("kernel32", SetLastError = true)] static extern uint SizeofResource(IntPtr module, IntPtr info);

    public sealed class Group {
        public object Name;
        public ushort Language;
    }

    // The images of an .ico file and the RT_GROUP_ICON directory that names them FirstIconId onwards.
    public static List<byte[]> Images(byte[] ico, out byte[] group) {
        if (ico.Length < 6 || BitConverter.ToUInt16(ico, 0) != 0 || BitConverter.ToUInt16(ico, 2) != 1) throw new InvalidDataException("not an .ico file");
        int count = BitConverter.ToUInt16(ico, 4);
        if (count == 0 || ico.Length < 6 + 16 * count) throw new InvalidDataException("the .ico file lists no images");
        if (count > 256) throw new InvalidDataException("the .ico file lists too many images");
        var images = new List<byte[]>();
        group = new byte[6 + 14 * count];
        Array.Copy(ico, group, 6);
        for (int i = 0; i < count; i++) {
            int entry = 6 + 16 * i;
            long size = BitConverter.ToUInt32(ico, entry + 8), offset = BitConverter.ToUInt32(ico, entry + 12);
            if (size == 0 || offset + size > ico.Length) throw new InvalidDataException("an image lies outside the .ico file");
            var image = new byte[size];
            Array.Copy(ico, offset, image, 0, size);
            images.Add(image);
            Array.Copy(ico, entry, group, 6 + 14 * i, 12);
            BitConverter.GetBytes((ushort)(FirstIconId + i)).CopyTo(group, 6 + 14 * i + 12);
        }
        return images;
    }

    public static List<Group> Groups(string exe) {
        return Names(exe, RtGroupIcon);
    }

    public static List<Group> Names(string exe, int type) {
        var groups = new List<Group>();
        IntPtr module = LoadLibraryEx(exe, IntPtr.Zero, LoadAsDatafile);
        if (module == IntPtr.Zero) throw new Win32Exception();
        try {
            EnumLanguage language = (m, t, name, lang, p) => { groups.Add(new Group { Name = Copy(name), Language = lang }); return true; };
            EnumName names = (m, t, name, p) => { EnumResourceLanguages(m, t, name, language, IntPtr.Zero); return true; };
            EnumResourceNames(module, (IntPtr)type, names, IntPtr.Zero);
        } finally {
            FreeLibrary(module);
        }
        return groups;
    }

    public static byte[] Read(string exe, int type, Group group) {
        IntPtr module = LoadLibraryEx(exe, IntPtr.Zero, LoadAsDatafile);
        if (module == IntPtr.Zero) throw new Win32Exception();
        IntPtr name = Pointer(group.Name);
        try {
            IntPtr info = FindResourceEx(module, (IntPtr)type, name, group.Language);
            if (info == IntPtr.Zero) throw new Win32Exception();
            var bytes = new byte[SizeofResource(module, info)];
            Marshal.Copy(LockResource(LoadResource(module, info)), bytes, 0, bytes.Length);
            return bytes;
        } finally {
            Free(name);
            FreeLibrary(module);
        }
    }

    public static void Set(string exe, string ico) {
        byte[] group;
        var images = Images(File.ReadAllBytes(ico), out group);
        var targets = Groups(exe);
        if (!targets.Exists(g => g.Name is int && (int)g.Name == 1)) targets.Add(new Group { Name = 1, Language = 0 });
        IntPtr update = BeginUpdateResource(exe, false);
        if (update == IntPtr.Zero) throw new Win32Exception();
        bool written = false;
        try {
            for (int i = 0; i < images.Count; i++) {
                if (!UpdateResource(update, (IntPtr)RtIcon, (IntPtr)(FirstIconId + i), 0, images[i], (uint)images[i].Length)) throw new Win32Exception();
            }
            foreach (var target in targets) {
                IntPtr name = Pointer(target.Name);
                try {
                    if (!UpdateResource(update, (IntPtr)RtGroupIcon, name, target.Language, group, (uint)group.Length)) throw new Win32Exception();
                } finally {
                    Free(name);
                }
            }
            written = true;
        } finally {
            if (!EndUpdateResource(update, !written) && written) throw new Win32Exception();
        }
    }

    public static byte[] VersionInfo(string version) {
        if (!Regex.IsMatch(version, @"^[0-9]{1,5}(\.[0-9]{1,5}){2,3}\z")) throw new InvalidDataException("the version is not 1.2.3 or 1.2.3.4");
        var n = new uint[4];
        var parts = version.Split('.');
        for (int i = 0; i < parts.Length; i++) {
            n[i] = uint.Parse(parts[i]);
            if (n[i] > ushort.MaxValue) throw new InvalidDataException("a version number is too large");
        }
        uint ms = n[0] << 16 | n[1], ls = n[2] << 16 | n[3];
        var fixedInfo = new List<byte>();
        foreach (uint v in new uint[] { 0xFEEF04BD, 0x10000, ms, ls, ms, ls, 0x3F, 0, 0x40004, 1, 0, 0, 0 }) fixedInfo.AddRange(BitConverter.GetBytes(v));
        var strings = new List<byte[]>();
        foreach (var kv in new[] {
            new[] { "CompanyName", "The Tarn contributors" }, new[] { "FileDescription", "Tarn" }, new[] { "FileVersion", version },
            new[] { "InternalName", "tarn" }, new[] { "OriginalFilename", "tarn.exe" }, new[] { "ProductName", "Tarn" }, new[] { "ProductVersion", version } }) {
            strings.Add(Node(kv[0], Encoding.Unicode.GetBytes(kv[1] + "\0"), 1, (ushort)(kv[1].Length + 1)));
        }
        var table = Node("StringFileInfo", null, 1, 0, Node("040904B0", null, 1, 0, strings.ToArray()));
        var translation = Node("VarFileInfo", null, 1, 0, Node("Translation", new byte[] { 0x09, 0x04, 0xB0, 0x04 }, 0, 4));
        return Node("VS_VERSION_INFO", fixedInfo.ToArray(), 0, 52, table, translation);
    }

    static byte[] Node(string key, byte[] value, ushort type, ushort valueLength, params byte[][] children) {
        var node = new List<byte>();
        node.AddRange(new byte[2]);
        node.AddRange(BitConverter.GetBytes(valueLength));
        node.AddRange(BitConverter.GetBytes(type));
        node.AddRange(Encoding.Unicode.GetBytes(key + "\0"));
        while (node.Count % 4 != 0) node.Add(0);
        if (value != null) node.AddRange(value);
        foreach (var child in children) {
            while (node.Count % 4 != 0) node.Add(0);
            node.AddRange(child);
        }
        var bytes = node.ToArray();
        BitConverter.GetBytes((ushort)bytes.Length).CopyTo(bytes, 0);
        return bytes;
    }

    public static void SetVersion(string exe, string version) {
        var info = VersionInfo(version);
        var targets = Names(exe, RtVersion);
        if (targets.Count == 0) targets.Add(new Group { Name = 1, Language = 1033 });
        IntPtr update = BeginUpdateResource(exe, false);
        if (update == IntPtr.Zero) throw new Win32Exception();
        bool written = false;
        try {
            foreach (var target in targets) {
                IntPtr name = Pointer(target.Name);
                try {
                    if (!UpdateResource(update, (IntPtr)RtVersion, name, target.Language, info, (uint)info.Length)) throw new Win32Exception();
                } finally {
                    Free(name);
                }
            }
            written = true;
        } finally {
            if (!EndUpdateResource(update, !written) && written) throw new Win32Exception();
        }
    }

    static object Copy(IntPtr name) {
        return ((long)name >> 16) == 0 ? (object)(int)name : Marshal.PtrToStringUni(name);
    }

    static IntPtr Pointer(object name) {
        return name is int ? (IntPtr)(int)name : Marshal.StringToHGlobalUni((string)name);
    }

    static void Free(IntPtr name) {
        if (((long)name >> 16) != 0) Marshal.FreeHGlobal(name);
    }
}
'@

if ($Exe) {
    if (-not $Icon) { throw 'usage: set-exe-icon.ps1 -Exe <file.exe> -Icon <file.ico> [-Version <1.2.3>]' }
    $path = (Resolve-Path -LiteralPath $Exe).ProviderPath
    [TarnIcon]::Set($path, (Resolve-Path -LiteralPath $Icon).ProviderPath)
    if ($Version) { [TarnIcon]::SetVersion($path, $Version) }
}
