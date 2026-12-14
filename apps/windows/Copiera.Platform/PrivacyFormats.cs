using Windows.Win32;

namespace Copiera.Platform;

/// <summary>
/// Clipboard formats that password managers and other apps add to say "do not record this".
/// See https://learn.microsoft.com/windows/win32/dataxchg/clipboard-formats#cloud-clipboard-and-clipboard-history-formats.
/// </summary>
internal static class PrivacyFormats
{
    public const string ExcludeFromMonitors = "ExcludeClipboardContentFromMonitorProcessing";
    private static readonly uint[] Formats =
    [
        Register(ExcludeFromMonitors),
        Register("CanIncludeInClipboardHistory"), // Present with 0 when an app opts out of history.
        Register("CanUploadToCloudClipboard"),
        Register("Clipboard Viewer Ignore"), // Older convention, still set by some password managers.
    ];

    /// <summary>True when any privacy marker is on the clipboard (checked without opening it).</summary>
    public static bool IsMarkedPrivate() => Formats.Any(f => f != 0 && PInvoke.IsClipboardFormatAvailable(f));

    private static uint Register(string name) => PInvoke.RegisterClipboardFormat(name);
}
