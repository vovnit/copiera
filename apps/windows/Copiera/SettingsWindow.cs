using Copiera.Platform;
using Copiera.Presentation;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media;
using Windows.Graphics;

namespace Copiera;

/// <summary>The settings window: Mica, a tall title bar, centered on the current monitor.</summary>
internal sealed class SettingsWindow : Window
{
    private readonly SettingsView _view;

    public SettingsWindow(SettingsViewModel viewModel, ILocalizer text)
    {
        Handle = WinRT.Interop.WindowNative.GetWindowHandle(this);
        _view = new SettingsView(viewModel, text);
        Content = _view;
        Title = text.Get("SettingsWindowTitle/Text");
        SystemBackdrop = new MicaBackdrop();
        ExtendsContentIntoTitleBar = true;
        SetTitleBar(_view.TitleBar);
        AppWindow.TitleBar.PreferredHeightOption = TitleBarHeightOption.Tall;
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "Copiera.ico"));

        var scale = Displays.ScaleAt(Displays.CursorPosition());
        var size = new SizeInt32((int)(1000 * scale), (int)(740 * scale));
        var area = DisplayArea.GetFromPoint(new PointInt32(Displays.CursorPosition().X, Displays.CursorPosition().Y), DisplayAreaFallback.Nearest).WorkArea;
        size = new SizeInt32(Math.Min(size.Width, area.Width), Math.Min(size.Height, area.Height));
        AppWindow.MoveAndResize(new RectInt32(area.X + ((area.Width - size.Width) / 2), area.Y + ((area.Height - size.Height) / 2), size.Width, size.Height));
    }

    public nint Handle { get; }

    public void ShowShortcutTaken() => _view.ShowShortcutTaken();
}
