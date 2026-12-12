using System;
using System.Runtime.InteropServices;
using System.Security.Principal;
using System.Threading;
using System.Windows.Forms;

// Stable across versions, install paths and data profiles. Local isolates
// Windows sessions; the SID separates users sharing a session.
internal sealed class LauncherSingleInstance : IDisposable
{
    private const string ApplicationId = "LarpLauncher.9a3c82c9-f239-4de0-bb27-67ae8455f201";
    private readonly Mutex mutex;
    private readonly EventWaitHandle activate;
    private readonly string windowProperty;
    private Form window;
    private Thread listener;
    private volatile bool stopping;
    private bool disposed;
    internal bool IsPrimary { get; private set; }

    private LauncherSingleInstance(string identity)
    {
        string user;
        using (var identityToken = WindowsIdentity.GetCurrent()) user = identityToken.User.Value;
        string name = @"Local\" + ApplicationId + "." + user + "." + identity;
        windowProperty = ApplicationId + "." + user + "." + identity + ".Window";
        mutex = new Mutex(false, name + ".Owner");
        try { activate = new EventWaitHandle(false, EventResetMode.AutoReset, name + ".Activate"); }
        catch { mutex.Dispose(); throw; }
        try { IsPrimary = mutex.WaitOne(0); }
        catch (AbandonedMutexException) { IsPrimary = true; }
        if (!IsPrimary)
        {
            // A hidden or renamed launcher is still identifiable. The new
            // process can pass its foreground permission to the existing one.
            IntPtr previous = FindWindow();
            uint process;
            if (previous != IntPtr.Zero && GetWindowThreadProcessId(previous, out process) != 0)
                AllowSetForegroundWindow(process);
            // Auto-reset retains an early request until the owner finishes
            // creating its window, without a startup timeout or polling loop.
            activate.Set();
        }
    }

    internal static LauncherSingleInstance Enter()
    {
        return Enter("Main");
    }

    // Separate identities let the multiprocess regression avoid the user's
    // running launcher while exercising the same production implementation.
    internal static LauncherSingleInstance Enter(string identity)
    {
        return new LauncherSingleInstance(identity);
    }

    internal void Attach(Form form, Action restore)
    {
        if (!IsPrimary || window != null) throw new InvalidOperationException("Only the primary launcher can attach one window.");
        window = form;
        form.HandleCreated += HandleCreated;
        form.HandleDestroyed += HandleDestroyed;
        SetProp(form.Handle, windowProperty, new IntPtr(1));
        listener = new Thread(delegate()
        {
            while (!stopping)
            {
                activate.WaitOne();
                if (stopping) return;
                try
                {
                    form.BeginInvoke((MethodInvoker)delegate
                    {
                        if (!stopping && !form.IsDisposed) restore();
                    });
                }
                catch (InvalidOperationException) { if (form.IsDisposed || stopping) return; }
            }
        }) { IsBackground = true, Name = "launcher-activation" };
        listener.Start();
    }

    private void HandleCreated(object sender, EventArgs args)
    {
        SetProp(window.Handle, windowProperty, new IntPtr(1));
    }

    private void HandleDestroyed(object sender, EventArgs args)
    {
        if (window.IsHandleCreated) RemoveProp(window.Handle, windowProperty);
    }

    private IntPtr FindWindow()
    {
        IntPtr found = IntPtr.Zero;
        EnumWindows(delegate(IntPtr handle, IntPtr ignored)
        {
            if (GetProp(handle, windowProperty) == IntPtr.Zero) return true;
            found = handle;
            return false;
        }, IntPtr.Zero);
        return found;
    }

    public void Dispose()
    {
        if (disposed) return;
        disposed = true;
        stopping = true;
        if (listener != null)
        {
            activate.Set();
            listener.Join();
        }
        if (window != null)
        {
            window.HandleCreated -= HandleCreated;
            window.HandleDestroyed -= HandleDestroyed;
            if (window.IsHandleCreated) RemoveProp(window.Handle, windowProperty);
        }
        if (IsPrimary) mutex.ReleaseMutex();
        activate.Dispose();
        mutex.Dispose();
    }

    private delegate bool EnumWindowsCallback(IntPtr window, IntPtr parameter);
    [DllImport("user32.dll")] private static extern bool EnumWindows(EnumWindowsCallback callback, IntPtr parameter);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern bool SetProp(IntPtr window, string name, IntPtr value);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern IntPtr GetProp(IntPtr window, string name);
    [DllImport("user32.dll", CharSet = CharSet.Unicode)] private static extern IntPtr RemoveProp(IntPtr window, string name);
    [DllImport("user32.dll")] private static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
    [DllImport("user32.dll")] private static extern bool AllowSetForegroundWindow(uint process);
}
