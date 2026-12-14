using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Copiera.Platform;

/// <summary>Hides a window from screenshots, screen sharing and recording while secrets are shown.</summary>
public static class ScreenCapture
{
    public static void Exclude(nint window, bool exclude)
    {
        var hwnd = (HWND)window;
        if (!exclude)
        {
            PInvoke.SetWindowDisplayAffinity(hwnd, WINDOW_DISPLAY_AFFINITY.WDA_NONE);
        }
        else if (!PInvoke.SetWindowDisplayAffinity(hwnd, WINDOW_DISPLAY_AFFINITY.WDA_EXCLUDEFROMCAPTURE))
        {
            // Before Windows 10 2004 the window can only be shown black in captures.
            PInvoke.SetWindowDisplayAffinity(hwnd, WINDOW_DISPLAY_AFFINITY.WDA_MONITOR);
        }
    }
}
