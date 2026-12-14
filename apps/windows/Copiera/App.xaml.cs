using System.Diagnostics;
using Copiera.Core;
using Copiera.Platform;
using Copiera.Presentation;
using Microsoft.UI.Dispatching;
using Microsoft.UI.Xaml;
using Microsoft.Windows.AppLifecycle;
using Windows.Storage;
using LaunchArgs = Windows.ApplicationModel.Activation.ILaunchActivatedEventArgs;

namespace Copiera;

/// <summary>
/// Composition root. Copiera lives in the notification area: the shortcut or a click on the icon
/// opens the panel; launching the app again opens Settings.
/// </summary>
public partial class App : Application
{
    private static readonly TimeSpan Tick = TimeSpan.FromMinutes(1);
    private DispatcherQueue _dispatcher = null!;
    private CopieraEngine _engine = null!;
    private EngineEvents _events = null!;
    private ILocalizer _text = null!;
    private MessageWindow _messages = null!;
    private HotKeyService _hotKeys = null!;
    private ClipboardMonitor _monitor = null!;
    private TrayIcon _tray = null!;
    private HelloUnlock _deviceUnlock = null!;
    private PanelWindow _panel = null!;
    private SettingsWindow? _settings;
    private DispatcherQueueTimer? _timer;
    private long _minutes;
    private int _syncing;

    public App()
    {
        InitializeComponent();
        // Closing Settings must not end the app: it keeps running in the notification area.
        DispatcherShutdownMode = DispatcherShutdownMode.OnExplicitShutdown;
        UnhandledException += (_, e) => Trace.TraceError($"Copiera: {e.Exception}");
    }

    protected override void OnLaunched(Microsoft.UI.Xaml.LaunchActivatedEventArgs args)
    {
        _dispatcher = DispatcherQueue.GetForCurrentThread();
        var dataDir = DataDirectory();
        var secrets = new DpapiSecretStore(Path.Combine(dataDir, "secrets"));
        _engine = new CopieraEngine(new EngineConfig(dataDir, Core.Platform.Windows), secrets);
        _events = new EngineEvents(); // Posts engine events to this (UI) thread.
        _engine.SetObserver(_events);
        _text = new ResourceLocalizer();
        _deviceUnlock = new HelloUnlock(_engine, secrets);

        _messages = new MessageWindow();
        _hotKeys = new HotKeyService(_messages);
        _hotKeys.Pressed += TogglePanel;
        _monitor = new ClipboardMonitor(_messages, _engine);
        _monitor.Failed += e => Trace.TraceWarning($"Copiera clipboard: {e.Message}");
        _panel = new PanelWindow(_engine, _events, _text, _deviceUnlock, ShowSettings);

        _tray = new TrayIcon(_messages, Path.Combine(AppContext.BaseDirectory, "Assets", "Copiera.ico"), "Copiera") { Menu = TrayMenu };
        _tray.Invoked += TogglePanel;

        var shortcutFree = _hotKeys.Register(_engine.Settings().Shortcut);
        UpdateTooltip();

        AppInstance.GetCurrent().Activated += (_, activation) => _dispatcher.TryEnqueue(() => Activate(activation, shortcutFree: true));
        StartTimer();
        Activate(AppInstance.GetCurrent().GetActivatedEventArgs(), shortcutFree);
    }

    private static string DataDirectory()
    {
        var dir = LaunchAtLogin.IsPackaged
            ? ApplicationData.Current.LocalFolder.Path
            : Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData), "Copiera");
        Directory.CreateDirectory(dir);
        return dir;
    }

    // ----- Activation ---------------------------------------------------------------------

    private void Activate(AppActivationArguments activation, bool shortcutFree)
    {
        var arguments = activation.Data is LaunchArgs launch ? launch.Arguments ?? "" : "";
        if (string.IsNullOrEmpty(arguments))
        {
            arguments = string.Join(' ', Environment.GetCommandLineArgs().Skip(1));
        }

        if (arguments.Contains("--toggle", StringComparison.OrdinalIgnoreCase))
        {
            TogglePanel();
        }
        else if (activation.Kind == ExtendedActivationKind.StartupTask
            || arguments.Contains(LaunchAtLogin.BackgroundArgument, StringComparison.OrdinalIgnoreCase))
        {
            // Started with Windows: stay in the notification area.
        }
        else
        {
            ShowSettings();
            if (!shortcutFree)
            {
                _settings?.ShowShortcutTaken();
            }
        }
    }

    public void TogglePanel()
    {
        if (_panel.IsOpen)
        {
            _panel.HidePanel();
        }
        else
        {
            _panel.Open(Paster.ForegroundWindow());
        }
    }

    public void ShowSettings()
    {
        _panel.HidePanel();
        if (_settings is null)
        {
            var system = new WindowsSystemIntegration(_hotKeys, () => _settings?.Handle ?? _messages.Handle);
            _settings = new SettingsWindow(new SettingsViewModel(_engine, _events, _text, system, _deviceUnlock), _text);
            _settings.Closed += (_, _) =>
            {
                _settings = null;
                UpdateTooltip();
            };
        }
        _settings.Activate();
    }

    public void Quit()
    {
        _timer?.Stop();
        _settings?.Close();
        _panel.Close();
        _tray.Dispose();
        _monitor.Dispose();
        _hotKeys.Dispose();
        _messages.Dispose();
        _engine.SetObserver(null);
        _engine.Dispose();
        Exit();
    }

    // ----- Notification area ------------------------------------------------------------------

    private List<TrayMenuItem> TrayMenu()
    {
        var settings = _engine.Settings();
        return
        [
            new(_text.Format("Tray_Open", _engine.ShortcutLabel(settings.Shortcut)), TogglePanel),
            new(_text.Get("Tray_Pause"), () => SetCapture(!settings.CaptureEnabled), Checked: !settings.CaptureEnabled),
            TrayMenuItem.Separator,
            new(_text.Get("Tray_Settings"), ShowSettings),
            new(_text.Get("Tray_Quit"), Quit),
        ];
    }

    private void SetCapture(bool enabled)
    {
        _engine.UpdateSettings(_engine.Settings() with { CaptureEnabled = enabled });
        UpdateTooltip();
    }

    private void UpdateTooltip()
    {
        var settings = _engine.Settings();
        _tray.Tooltip = settings.CaptureEnabled
            ? _text.Format("Tray_Tooltip", _engine.ShortcutLabel(settings.Shortcut))
            : _text.Get("Tray_TooltipPaused");
    }

    // ----- Background work ------------------------------------------------------------------------

    /// <summary>Retention, auto-lock and scheduled sync, once a minute (and shortly after start).</summary>
    private void StartTimer()
    {
        _timer = _dispatcher.CreateTimer();
        _timer.Interval = Tick;
        _timer.Tick += (_, _) => OnTick();
        _timer.Start();
        var first = _dispatcher.CreateTimer();
        first.Interval = TimeSpan.FromSeconds(3);
        first.IsRepeating = false;
        first.Tick += (_, _) => OnTick(syncNow: true);
        first.Start();
    }

    private void OnTick(bool syncNow = false)
    {
        _minutes++;
        var settings = _engine.Settings();
        var interval = Math.Max(1u, settings.Sync.IntervalMinutes);
        var sync = settings.Sync.Provider != SyncProvider.None && (syncNow || _minutes % interval == 0);
        if (sync && Interlocked.Exchange(ref _syncing, 1) == 1)
        {
            sync = false; // The previous sync is still running.
        }
        _ = Task.Run(() =>
        {
            try
            {
                _engine.RunMaintenance();
                if (sync && _engine.SyncHasPassphrase())
                {
                    _engine.SyncNow();
                }
            }
            catch (CopieraException e)
            {
                Trace.TraceWarning($"Copiera maintenance: {e.Message}"); // Sync errors also reach SyncStatus.
            }
            finally
            {
                if (sync)
                {
                    Volatile.Write(ref _syncing, 0);
                }
            }
        });
    }
}
