#if !PORTABLE_BRANDING
using System.Reflection;

[assembly: AssemblyTitle("Larp 独立启动器")]
[assembly: AssemblyProduct("Larp 独立启动器")]
[assembly: AssemblyVersion("1.1.13.0")]
[assembly: AssemblyFileVersion("1.1.13.0")]
[assembly: AssemblyInformationalVersion("1.1.13.0")]

internal static class LauncherBranding
{
    internal const string Title = "Larp 独立启动器";
    internal const string Brand = "Larp";
    internal const string Version = "v1.1.13";
}
#endif
