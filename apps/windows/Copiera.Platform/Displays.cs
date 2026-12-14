using System.Drawing;
using Windows.Win32;
using Windows.Win32.Graphics.Gdi;
using Windows.Win32.UI.HiDpi;

namespace Copiera.Platform;

/// <summary>Where the pointer is and how large things are drawn there.</summary>
public static class Displays
{
    public static Point CursorPosition() => PInvoke.GetCursorPos(out var point) ? new Point(point.X, point.Y) : Point.Empty;

    /// <summary>The scale factor (1.0 = 96 DPI) of the monitor at a point in physical pixels.</summary>
    public static double ScaleAt(Point point)
    {
        var monitor = PInvoke.MonitorFromPoint(new System.Drawing.Point(point.X, point.Y), MONITOR_FROM_FLAGS.MONITOR_DEFAULTTONEAREST);
        return PInvoke.GetDpiForMonitor(monitor, MONITOR_DPI_TYPE.MDT_EFFECTIVE_DPI, out var dpi, out _).Succeeded ? dpi / 96.0 : 1.0;
    }
}
