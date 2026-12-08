using System;
using System.IO;
using System.Runtime.InteropServices;
using System.Windows.Forms;

internal static class NativeFolderPicker
{
    private const uint PickFolders = 0x00000020;
    private const uint ForceFileSystem = 0x00000040;
    private const uint PathMustExist = 0x00000800;
    private const uint FileSystemPath = 0x80058000;
    private const int Cancelled = unchecked((int)0x800704c7U);

    // A successful native call may still have been cancelled. Only an unavailable
    // shell dialog should fall through to the legacy picker.
    internal static bool TryShow(IWin32Window owner, string title, string initial, out string selected)
    {
        selected = null;
        using (var theme = DialogTheme.Enter())
        {
            IFileDialog dialog = null;
            IShellItem folder = null;
            IShellItem result = null;
            try
            {
                dialog = (IFileDialog)new FileOpenDialog();
                uint flags;
                dialog.GetOptions(out flags);
                dialog.SetOptions(flags | PickFolders | ForceFileSystem | PathMustExist);
                dialog.SetTitle(title);
                if (Directory.Exists(initial))
                {
                    Guid itemId = typeof(IShellItem).GUID;
                    if (SHCreateItemFromParsingName(Path.GetFullPath(initial), IntPtr.Zero, ref itemId, out folder) >= 0)
                        dialog.SetFolder(folder);
                }

                int status = dialog.Show(owner.Handle);
                if (status == Cancelled) return true;
                Marshal.ThrowExceptionForHR(status);
                dialog.GetResult(out result);
                IntPtr name;
                result.GetDisplayName(FileSystemPath, out name);
                try { selected = Marshal.PtrToStringUni(name); }
                finally { Marshal.FreeCoTaskMem(name); }
                return true;
            }
            catch (COMException) { return false; }
            catch (InvalidCastException) { return false; }
            finally
            {
                if (result != null) Marshal.ReleaseComObject(result);
                if (folder != null) Marshal.ReleaseComObject(folder);
                if (dialog != null) Marshal.ReleaseComObject(dialog);
            }
        }
    }

    [ComImport, Guid("DC1C5A9C-E88A-4DDE-A5A1-60F82A20AEF7")]
    private class FileOpenDialog { }

    [ComImport, Guid("42F85136-DB7E-439C-85F1-E4075D135FC8"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IFileDialog
    {
        [PreserveSig] int Show(IntPtr owner);
        void SetFileTypes(uint count, IntPtr filters);
        void SetFileTypeIndex(uint index);
        void GetFileTypeIndex(out uint index);
        void Advise(IntPtr events, out uint cookie);
        void Unadvise(uint cookie);
        void SetOptions(uint options);
        void GetOptions(out uint options);
        void SetDefaultFolder(IShellItem folder);
        void SetFolder(IShellItem folder);
        void GetFolder(out IShellItem folder);
        void GetCurrentSelection(out IShellItem selection);
        void SetFileName([MarshalAs(UnmanagedType.LPWStr)] string fileName);
        void GetFileName(out IntPtr fileName);
        void SetTitle([MarshalAs(UnmanagedType.LPWStr)] string title);
        void SetOkButtonLabel([MarshalAs(UnmanagedType.LPWStr)] string text);
        void SetFileNameLabel([MarshalAs(UnmanagedType.LPWStr)] string label);
        void GetResult(out IShellItem item);
    }

    [ComImport, Guid("43826D1E-E718-42EE-BC55-A1E261C37BFE"), InterfaceType(ComInterfaceType.InterfaceIsIUnknown)]
    private interface IShellItem
    {
        void BindToHandler(IntPtr context, ref Guid handler, ref Guid iid, out IntPtr result);
        void GetParent(out IShellItem parent);
        void GetDisplayName(uint kind, out IntPtr name);
    }

    [DllImport("shell32.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
    private static extern int SHCreateItemFromParsingName(
        string path, IntPtr context, ref Guid iid, out IShellItem item);

    private sealed class DialogTheme : IDisposable
    {
        [UnmanagedFunctionPointer(CallingConvention.Winapi)]
        private delegate int PreferredAppMode(int mode);

        [UnmanagedFunctionPointer(CallingConvention.Winapi)]
        private delegate void RefreshPolicy();

        private static readonly PreferredAppMode SetMode;
        private static readonly RefreshPolicy Refresh;
        private readonly int previousMode;

        static DialogTheme()
        {
            // The optional uxtheme ordinals are scoped to known Windows 11 builds.
            // An older or unrecognized shell keeps its own native dialog theme.
            var version = new OsVersion { Size = Marshal.SizeOf(typeof(OsVersion)) };
            if (RtlGetVersion(ref version) != 0 || version.Major != 10 ||
                version.Build < 22000 || version.Build >= 30000) return;
            const uint searchSystem32 = 0x00000800;
            IntPtr module = LoadLibraryEx("uxtheme.dll", IntPtr.Zero, searchSystem32);
            if (module == IntPtr.Zero) return;
            IntPtr set = GetProcAddress(module, new IntPtr(135));
            if (set == IntPtr.Zero) return;
            SetMode = (PreferredAppMode)Marshal.GetDelegateForFunctionPointer(set, typeof(PreferredAppMode));
            IntPtr refresh = GetProcAddress(module, new IntPtr(104));
            if (refresh != IntPtr.Zero)
                Refresh = (RefreshPolicy)Marshal.GetDelegateForFunctionPointer(refresh, typeof(RefreshPolicy));
        }

        private DialogTheme(int previous)
        {
            previousMode = previous;
        }

        internal static DialogTheme Enter()
        {
            if (SetMode == null || SystemInformation.HighContrast) return null;
            // AllowDark follows the current Windows app preference, including light mode.
            const int allowDark = 1;
            if (Refresh != null) Refresh();
            return new DialogTheme(SetMode(allowDark));
        }

        public void Dispose()
        {
            SetMode(previousMode);
        }

        [StructLayout(LayoutKind.Sequential, CharSet = CharSet.Unicode)]
        private struct OsVersion
        {
            internal int Size;
            internal int Major;
            internal int Minor;
            internal int Build;
            internal int Platform;
            [MarshalAs(UnmanagedType.ByValTStr, SizeConst = 128)]
            internal string ServicePack;
        }

        [DllImport("ntdll.dll", CharSet = CharSet.Unicode, ExactSpelling = true)]
        private static extern int RtlGetVersion(ref OsVersion version);

        [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
        private static extern IntPtr LoadLibraryEx(string path, IntPtr file, uint flags);

        [DllImport("kernel32.dll", ExactSpelling = true)]
        private static extern IntPtr GetProcAddress(IntPtr module, IntPtr ordinal);
    }
}
