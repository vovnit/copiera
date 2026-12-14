using System.Diagnostics;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.System.Threading;

namespace Copiera.Platform;

/// <summary>The app that put something on the clipboard, identified by its executable.</summary>
public readonly record struct SourceApp(string Id, string Name, uint ProcessId)
{
    private static readonly Dictionary<string, string> Names = new(StringComparer.OrdinalIgnoreCase);

    /// <summary>The clipboard owner's process, else the foreground window's.</summary>
    public static SourceApp? OfClipboardOwner()
    {
        var owner = PInvoke.GetClipboardOwner();
        return FromWindow(owner.IsNull ? PInvoke.GetForegroundWindow() : owner);
    }

    public static SourceApp? FromWindow(nint window) => FromWindow((HWND)window);

    internal static unsafe SourceApp? FromWindow(HWND window)
    {
        if (window.IsNull)
        {
            return null;
        }
        uint pid;
        if (PInvoke.GetWindowThreadProcessId(window, &pid) == 0 || pid == 0)
        {
            return null;
        }
        var path = ImagePath(pid);
        if (path is null)
        {
            return null;
        }
        return new SourceApp(Path.GetFileName(path).ToLowerInvariant(), DisplayName(path), pid);
    }

    private static unsafe string? ImagePath(uint pid)
    {
        using var process = new SafeProcess(PInvoke.OpenProcess(PROCESS_ACCESS_RIGHTS.PROCESS_QUERY_LIMITED_INFORMATION, false, pid));
        if (process.Handle.IsNull)
        {
            return null;
        }
        Span<char> buffer = stackalloc char[1024];
        fixed (char* p = buffer)
        {
            var length = (uint)buffer.Length;
            return PInvoke.QueryFullProcessImageName(process.Handle, PROCESS_NAME_FORMAT.PROCESS_NAME_WIN32, p, &length)
                ? new string(p, 0, (int)length)
                : null;
        }
    }

    /// <summary>The file description ("Microsoft Edge"), cached per executable.</summary>
    private static string DisplayName(string path)
    {
        if (!Names.TryGetValue(path, out var name))
        {
            try
            {
                name = FileVersionInfo.GetVersionInfo(path).FileDescription;
            }
            catch (FileNotFoundException)
            {
            }
            name = string.IsNullOrWhiteSpace(name) ? Path.GetFileNameWithoutExtension(path) : name.Trim();
            Names[path] = name;
        }
        return name;
    }

    private readonly struct SafeProcess(HANDLE handle) : IDisposable
    {
        public HANDLE Handle { get; } = handle;

        public void Dispose()
        {
            if (!Handle.IsNull)
            {
                PInvoke.CloseHandle(Handle);
            }
        }
    }
}
