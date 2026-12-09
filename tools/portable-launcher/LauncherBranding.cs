#if !PORTABLE_BRANDING
using System.Reflection;

[assembly: AssemblyTitle(LauncherBranding.Title)]
[assembly: AssemblyProduct(LauncherBranding.Title)]
[assembly: AssemblyVersion("1.1.15.0")]
[assembly: AssemblyFileVersion("1.1.15.0")]
[assembly: AssemblyInformationalVersion("1.1.15.0")]

internal static partial class LauncherBranding
{
#if !PORTABLE_LAUNCHER_TITLE
    internal const string Title = "Larp 独立启动器";
#endif
    internal const string Brand = "Larp";
    internal const string Version = "v1.1.15";
}
#endif
