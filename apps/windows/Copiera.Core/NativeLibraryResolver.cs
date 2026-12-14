using System.Reflection;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;

namespace Copiera.Core;

/// <summary>
/// Finds the native core in <c>runtimes/&lt;rid&gt;/native/</c> next to the app, where the project
/// copies it, so the same output folder works for x64 and Arm64 (and for tests on Linux/macOS).
/// </summary>
internal static class NativeLibraryResolver
{
    private const string LibraryName = "copiera_api";

    // A module initializer is the only way to install the resolver before the first P/Invoke
    // without every app having to remember to call something first.
#pragma warning disable CA2255
    [ModuleInitializer]
#pragma warning restore CA2255
    internal static void Register() =>
        NativeLibrary.SetDllImportResolver(typeof(NativeLibraryResolver).Assembly, Resolve);

    private static IntPtr Resolve(string name, Assembly assembly, DllImportSearchPath? searchPath)
    {
        if (name != LibraryName)
        {
            return IntPtr.Zero;
        }
        var file = OperatingSystem.IsWindows() ? $"{LibraryName}.dll"
            : OperatingSystem.IsMacOS() ? $"lib{LibraryName}.dylib"
            : $"lib{LibraryName}.so";
        var candidate = Path.Combine(AppContext.BaseDirectory, "runtimes", RuntimeInformation.RuntimeIdentifier, "native", file);
        if (NativeLibrary.TryLoad(candidate, out var handle))
        {
            return handle;
        }
        // Packaged (MSIX) builds place the library next to the executable.
        return NativeLibrary.TryLoad(name, assembly, searchPath, out handle) ? handle : IntPtr.Zero;
    }
}
