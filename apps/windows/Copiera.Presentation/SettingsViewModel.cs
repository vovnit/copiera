using System.Collections.ObjectModel;
using System.Runtime.CompilerServices;
using CommunityToolkit.Mvvm.ComponentModel;
using Copiera.Core;

namespace Copiera.Presentation;

/// <summary>
/// Settings window. Each property writes through to the core immediately (no Save button), as
/// Windows Settings does. Slow work (Argon2, network) runs off the UI thread.
/// </summary>
public sealed partial class SettingsViewModel : ObservableObject
{
    public static readonly uint[] MaxItemsChoices = [500, 1_000, 5_000, 20_000, 0];
    public static readonly uint[] AutoLockChoices = [1, 5, 15, 60, 0];
    public static readonly uint[] UnprotectedTtlChoices = [5, 60, 1_440, 10_080];
    public static readonly uint[] SyncIntervalChoices = [5, 15, 30, 60];

    private static readonly SyncProvider[] Providers = [SyncProvider.None, SyncProvider.WebDav, SyncProvider.Folder];

    private readonly ICopieraEngine _engine;
    private readonly ILocalizer _text;
    private readonly ISystemIntegration _system;
    private readonly IDeviceUnlock _deviceUnlock;
    private Settings _settings;

    public SettingsViewModel(ICopieraEngine engine, EngineEvents events, ILocalizer text, ISystemIntegration system, IDeviceUnlock deviceUnlock)
    {
        _engine = engine;
        _text = text;
        _system = system;
        _deviceUnlock = deviceUnlock;
        _settings = engine.Settings();
        Vault = engine.VaultStatus();
        Sync = engine.SyncStatus();
        ExcludedApps = [.. _settings.ExcludedApps];
        events.VaultChanged += (_, status) => Vault = status;
        events.SyncChanged += (_, status) => Sync = status;
        ReloadSnippets();
    }

    // ----- General ------------------------------------------------------------------------------

    public string ShortcutLabel => _engine.ShortcutLabel(_settings.Shortcut);

    public string LabelFor(Shortcut shortcut) => _engine.ShortcutLabel(shortcut);

    /// <summary>Applies a recorded shortcut; returns an error message if Windows refused it.</summary>
    public string? SetShortcut(Shortcut shortcut)
    {
        if (!_system.ApplyShortcut(shortcut))
        {
            _system.ApplyShortcut(_settings.Shortcut);
            return _text.Get("Error_ShortcutTaken");
        }
        Update(s => s with { Shortcut = shortcut }, nameof(ShortcutLabel));
        return null;
    }

    public void ResetShortcut() => SetShortcut(CopieraApiMethods.DefaultSettings().Shortcut);

    public bool PasteDirectly { get => _settings.PasteDirectly; set => Update(s => s with { PasteDirectly = value }); }

    public bool PastePlainText { get => _settings.PastePlainText; set => Update(s => s with { PastePlainText = value }); }

    [ObservableProperty]
    public partial bool LaunchAtLogin { get; set; }

    public async Task LoadSystemStateAsync()
    {
        LaunchAtLogin = await _system.GetLaunchAtLoginAsync();
        DeviceUnlockAvailable = await _deviceUnlock.IsAvailableAsync();
        OnPropertyChanged(nameof(DeviceUnlockEnabled));
    }

    public async Task SetLaunchAtLoginAsync(bool enabled)
    {
        var result = await _system.SetLaunchAtLoginAsync(enabled);
        LaunchAtLogin = result;
        Update(s => s with { LaunchAtLogin = result });
    }

    // ----- Capture --------------------------------------------------------------------------------

    public bool CaptureEnabled { get => _settings.CaptureEnabled; set => Update(s => s with { CaptureEnabled = value }); }

    public bool IgnoreConcealed { get => _settings.IgnoreConcealed; set => Update(s => s with { IgnoreConcealed = value }); }

    public bool IgnoreTransient { get => _settings.IgnoreTransient; set => Update(s => s with { IgnoreTransient = value }); }

    public double MaxImageMb { get => _settings.MaxImageMb; set => Update(s => s with { MaxImageMb = (uint)Math.Clamp(value, 1, 200) }); }

    public ObservableCollection<string> ExcludedApps { get; }

    public void AddExcludedApp(string app)
    {
        app = app.Trim();
        if (app.Length == 0 || ExcludedApps.Contains(app, StringComparer.OrdinalIgnoreCase))
        {
            return;
        }
        ExcludedApps.Add(app);
        Update(s => s with { ExcludedApps = [.. ExcludedApps] }, nameof(ExcludedApps));
    }

    public void RemoveExcludedApp(string app)
    {
        if (ExcludedApps.Remove(app))
        {
            Update(s => s with { ExcludedApps = [.. ExcludedApps] }, nameof(ExcludedApps));
        }
    }

    // ----- History --------------------------------------------------------------------------------

    public IReadOnlyList<string> RetentionOptions => Enum.GetValues<Retention>().Select(r => _text.Get($"Retention_{r}")).ToList();

    public int RetentionIndex { get => (int)_settings.Retention; set => Update(s => s with { Retention = (Retention)Math.Max(0, value) }); }

    public IReadOnlyList<string> MaxItemsOptions => MaxItemsChoices.Select(n => n == 0 ? _text.Get("Unlimited") : _text.Plural("Items", n)).ToList();

    public int MaxItemsIndex
    {
        get => IndexOf(MaxItemsChoices, _settings.MaxItems);
        set => Update(s => s with { MaxItems = MaxItemsChoices[Math.Clamp(value, 0, MaxItemsChoices.Length - 1)] });
    }

    public string? ClearHistory() => Run(() => _engine.ClearHistory(false));

    // ----- Privacy --------------------------------------------------------------------------------

    public bool DetectSensitive { get => _settings.DetectSensitive; set => Update(s => s with { DetectSensitive = value }); }

    [ObservableProperty]
    [NotifyPropertyChangedFor(nameof(HasPasscode), nameof(IsUnlocked), nameof(DeviceUnlockEnabled))]
    public partial VaultStatus Vault { get; set; }

    public bool HasPasscode => Vault.State != VaultState.NotSetUp;

    public bool IsUnlocked => Vault.State == VaultState.Unlocked;

    [ObservableProperty]
    public partial bool DeviceUnlockAvailable { get; set; }

    public bool DeviceUnlockEnabled => HasPasscode && _deviceUnlock.IsEnabled && Vault.DeviceUnlockEnabled;

    public IReadOnlyList<string> AutoLockOptions => AutoLockChoices.Select(m => Minutes(m, "AutoLock_Never")).ToList();

    public int AutoLockIndex
    {
        get => IndexOf(AutoLockChoices, _settings.AutoLockMinutes);
        set => Update(s => s with { AutoLockMinutes = AutoLockChoices[Math.Clamp(value, 0, AutoLockChoices.Length - 1)] });
    }

    public IReadOnlyList<string> UnprotectedTtlOptions => UnprotectedTtlChoices.Select(m => Minutes(m, null)).ToList();

    public int UnprotectedTtlIndex
    {
        get => IndexOf(UnprotectedTtlChoices, _settings.UnprotectedSensitiveTtlMinutes);
        set => Update(s => s with { UnprotectedSensitiveTtlMinutes = UnprotectedTtlChoices[Math.Clamp(value, 0, UnprotectedTtlChoices.Length - 1)] });
    }

    /// <summary>Returns an error message, or null on success.</summary>
    public Task<string?> SetUpPasscodeAsync(string passcode) => RunAsync(() => _engine.VaultSetup(passcode));

    public Task<string?> ChangePasscodeAsync(string current, string passcode) =>
        RunAsync(() => _engine.VaultChangePasscode(current, passcode));

    /// <summary>Opens the vault (Argon2id takes a moment: off the UI thread). Null or an error message.</summary>
    public Task<string?> UnlockAsync(string passcode) => RunAsync(() => _engine.VaultUnlock(passcode));

    public void Lock() => Run(_engine.VaultLock);

    public string? ResetVault()
    {
        _deviceUnlock.Disable();
        return Run(() => _engine.VaultReset());
    }

    public async Task SetDeviceUnlockAsync(bool enabled)
    {
        if (enabled)
        {
            await _deviceUnlock.EnableAsync();
        }
        else
        {
            _deviceUnlock.Disable();
        }
        Vault = _engine.VaultStatus();
    }

    // ----- Sync -----------------------------------------------------------------------------------

    public int ProviderIndex
    {
        get => Math.Max(0, Array.IndexOf(Providers, _settings.Sync.Provider));
        set
        {
            var provider = Providers[Math.Clamp(value, 0, Providers.Length - 1)];
            if (provider == SyncProvider.None && _settings.Sync.Provider != SyncProvider.None)
            {
                Run(_engine.SyncDisconnect);
            }
            Update(s => s with { Sync = s.Sync with { Provider = provider } }, nameof(ProviderIndex), nameof(IsWebDav), nameof(IsFolder), nameof(IsSyncOn));
        }
    }

    public bool IsSyncOn => _settings.Sync.Provider != SyncProvider.None;

    public bool IsWebDav => _settings.Sync.Provider == SyncProvider.WebDav;

    public bool IsFolder => _settings.Sync.Provider == SyncProvider.Folder;

    public string WebDavUrl { get => _settings.Sync.WebdavUrl ?? ""; set => Update(s => s with { Sync = s.Sync with { WebdavUrl = Blank(value) } }); }

    public string WebDavUsername { get => _settings.Sync.WebdavUsername ?? ""; set => Update(s => s with { Sync = s.Sync with { WebdavUsername = Blank(value) } }); }

    public string FolderPath => _settings.Sync.FolderPath ?? "";

    public bool SyncImages { get => _settings.Sync.SyncImages; set => Update(s => s with { Sync = s.Sync with { SyncImages = value } }); }

    public bool SyncSensitive { get => _settings.Sync.SyncSensitive; set => Update(s => s with { Sync = s.Sync with { SyncSensitive = value } }); }

    public IReadOnlyList<string> SyncIntervalOptions => SyncIntervalChoices.Select(m => Minutes(m, null)).ToList();

    public int SyncIntervalIndex
    {
        get => IndexOf(SyncIntervalChoices, _settings.Sync.IntervalMinutes);
        set => Update(s => s with { Sync = s.Sync with { IntervalMinutes = SyncIntervalChoices[Math.Clamp(value, 0, SyncIntervalChoices.Length - 1)] } });
    }

    [ObservableProperty]
    [NotifyPropertyChangedFor(nameof(SyncStatusText))]
    public partial SyncStatus Sync { get; set; }

    public string? SyncStatusText => Sync.Phase switch
    {
        SyncPhase.Syncing => _text.Get("Sync_Syncing"),
        SyncPhase.NeedsPassphrase => _text.Get("Sync_NeedsPassphrase"),
        SyncPhase.Error => Sync.LastError ?? _text.Get("Sync_Failed"),
        SyncPhase.Idle when Sync.LastSuccessAt is { } at => _text.Format("Sync_Last", Formatting.RelativeTime(at, DateTimeOffset.UtcNow, _text)),
        _ => null,
    };

    public void SetWebDavPassword(string password)
    {
        if (password.Length > 0)
        {
            Run(() => _engine.SyncSetWebdavPassword(password));
        }
    }

    public async Task PickFolderAsync()
    {
        if (await _system.PickFolderAsync() is { } path)
        {
            Update(s => s with { Sync = s.Sync with { FolderPath = path } }, nameof(FolderPath));
        }
    }

    /// <summary>
    /// Syncs now. Returns the remote state when a passphrase must be entered first (EMPTY: create
    /// one, INITIALIZED: enter the existing one), otherwise null.
    /// </summary>
    public async Task<RemoteState?> SyncNowAsync()
    {
        try
        {
            var hasPassphrase = await Task.Run(_engine.SyncHasPassphrase);
            if (!hasPassphrase)
            {
                return await Task.Run(_engine.SyncRemoteState);
            }
            await Task.Run(_engine.SyncNow);
        }
        catch (CopieraException.SyncPassphraseRequired)
        {
            return await Task.Run(_engine.SyncRemoteState);
        }
        catch (CopieraException)
        {
            // Reported through SyncStatus.
        }
        Sync = _engine.SyncStatus();
        return null;
    }

    public async Task<string?> SetSyncPassphraseAsync(string passphrase)
    {
        var error = await RunAsync(() =>
        {
            _engine.SyncSetPassphrase(passphrase);
            _engine.SyncNow();
        });
        Sync = _engine.SyncStatus();
        return error;
    }

    // ----- Snippets -----------------------------------------------------------------------------

    public ObservableCollection<Snippet> Snippets { get; } = [];

    public void ReloadSnippets()
    {
        Snippets.Clear();
        foreach (var snippet in _engine.Snippets(null))
        {
            Snippets.Add(snippet);
        }
    }

    public string? SaveSnippet(SnippetDraft draft)
    {
        var error = Run(() => _engine.SaveSnippet(draft));
        ReloadSnippets();
        return error;
    }

    public void DeleteSnippet(Snippet snippet)
    {
        Run(() => _engine.DeleteSnippet(snippet.Id));
        ReloadSnippets();
    }

    // ----- About ----------------------------------------------------------------------------------

    public string CoreVersion => CopieraApiMethods.CoreVersion();

    // ----- Helpers --------------------------------------------------------------------------------

    private void Update(Func<Settings, Settings> change, [CallerMemberName] string? property = null, params string[] alsoChanged)
    {
        var updated = change(_settings);
        if (updated == _settings)
        {
            return;
        }
        try
        {
            _engine.UpdateSettings(updated);
            _settings = updated;
        }
        catch (CopieraException)
        {
            // Rejected (invalid value): the property change below puts the UI back.
        }
        OnPropertyChanged(property);
        foreach (var name in alsoChanged)
        {
            OnPropertyChanged(name);
        }
    }

    private string? Run(Action action)
    {
        try
        {
            action();
            return null;
        }
        catch (CopieraException error)
        {
            return Formatting.Describe(error, _text);
        }
    }

    private string? Run<T>(Func<T> action) => Run(() => { _ = action(); });

    private async Task<string?> RunAsync(Action action)
    {
        try
        {
            await Task.Run(action);
            return null;
        }
        catch (CopieraException error)
        {
            return Formatting.Describe(error, _text);
        }
    }

    private string Minutes(uint minutes, string? zeroKey) => minutes switch
    {
        0 when zeroKey is not null => _text.Get(zeroKey),
        _ when minutes % 1_440 == 0 => _text.Plural("Duration_Days", minutes / 1_440),
        _ when minutes % 60 == 0 => _text.Plural("Duration_Hours", minutes / 60),
        _ => _text.Plural("Duration_Minutes", minutes),
    };

    private static int IndexOf(uint[] choices, uint value) => Math.Max(0, Array.IndexOf(choices, value));

    private static string? Blank(string value) => string.IsNullOrWhiteSpace(value) ? null : value.Trim();
}
