using Copiera.Core;
using Copiera.Platform;
using Copiera.Presentation;
using Microsoft.UI.Composition.SystemBackdrops;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Media;
using Windows.Graphics;

namespace Copiera;

/// <summary>
/// The bottom panel: a borderless, always-on-top acrylic window on the monitor with the pointer.
/// It is created once and only shown and hidden, so it opens instantly. It hides when it loses
/// focus, like a flyout.
/// </summary>
internal sealed class PanelWindow : Window, IShell
{
    private const int HeightEpx = 330;
    private const int MarginEpx = 12;
    private readonly ICopieraEngine _engine;
    private readonly IDeviceUnlock _deviceUnlock;
    private readonly PanelView _view;
    private nint _previous;
    private int _holdOpen; // Dialogs and the Windows Hello prompt take focus without closing the panel.

    public PanelWindow(ICopieraEngine engine, EngineEvents events, ILocalizer text, IDeviceUnlock deviceUnlock, Action openSettings)
    {
        _engine = engine;
        _deviceUnlock = deviceUnlock;
        Handle = WinRT.Interop.WindowNative.GetWindowHandle(this);
        ViewModel = new PanelViewModel(engine, events, this, text);
        _view = new PanelView(ViewModel, this, text, openSettings);
        Content = _view;
        Title = "Copiera";
        SystemBackdrop = new DesktopAcrylicBackdrop();

        AppWindow.IsShownInSwitchers = false;
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "Assets", "Copiera.ico"));
        if (AppWindow.Presenter is OverlappedPresenter presenter)
        {
            presenter.IsAlwaysOnTop = true;
            presenter.IsResizable = false;
            presenter.IsMaximizable = false;
            presenter.IsMinimizable = false;
            presenter.SetBorderAndTitleBar(hasBorder: true, hasTitleBar: false); // Keeps rounded corners.
        }
        AppWindow.Closing += (_, e) =>
        {
            e.Cancel = true; // Alt+F4 hides; Quit is in the notification-area menu.
            HidePanel();
        };
        Activated += (_, e) =>
        {
            if (e.WindowActivationState == WindowActivationState.Deactivated && _holdOpen == 0)
            {
                HidePanel();
            }
        };
    }

    public nint Handle { get; }

    public PanelViewModel ViewModel { get; }

    public bool IsOpen => AppWindow.IsVisible;

    /// <summary>Shows the panel over <paramref name="previous"/>, the window to paste into.</summary>
    public void Open(nint previous)
    {
        if (previous != Handle)
        {
            _previous = previous;
        }
        var cursor = Displays.CursorPosition();
        var area = DisplayArea.GetFromPoint(new PointInt32(cursor.X, cursor.Y), DisplayAreaFallback.Nearest).WorkArea;
        var scale = Displays.ScaleAt(cursor);
        var margin = (int)(MarginEpx * scale);
        var height = (int)(HeightEpx * scale);
        var bounds = new RectInt32(area.X + margin, area.Y + area.Height - height - margin, area.Width - (2 * margin), height);

        ViewModel.Opened();
        AppWindow.MoveAndResize(bounds);
        AppWindow.Show();
        AppWindow.MoveAndResize(bounds); // Again, in case moving between monitors rescaled it.
        Activate();
        _view.FocusCards();
    }

    public void HidePanel()
    {
        if (!AppWindow.IsVisible)
        {
            return;
        }
        ViewModel.Closed();
        ScreenCapture.Exclude(Handle, false);
        AppWindow.Hide();
    }

    /// <summary>Keeps the panel open while <paramref name="work"/> shows a dialog or prompt.</summary>
    public async Task<T> HoldOpenAsync<T>(Func<Task<T>> work)
    {
        _holdOpen++;
        try
        {
            return await work();
        }
        finally
        {
            _holdOpen--;
            if (AppWindow.IsVisible)
            {
                Activate();
            }
        }
    }

    // ----- IShell ---------------------------------------------------------------------------------

    public Task WriteClipboardAsync(ClipContent content, bool plainText) => ClipboardWriter.WriteAsync(content, plainText);

    public async Task PasteIntoPreviousAppAsync()
    {
        HidePanel();
        await Paster.PasteAsync(_previous);
    }

    public Task<bool> RequestUnlockAsync() => HoldOpenAsync(async () =>
    {
        if (_deviceUnlock.IsEnabled && _engine.VaultStatus().DeviceUnlockEnabled && await _deviceUnlock.UnlockAsync())
        {
            return true;
        }
        return await Dialogs.UnlockAsync(_view.XamlRoot, _view.Text, ViewModel.UnlockAsync);
    });
}
