using Copiera.Core;

namespace Copiera.Presentation.Tests;

internal sealed class MemorySecrets : SecretStore
{
    private readonly Dictionary<string, byte[]> _values = [];

    public byte[]? Get(string key) => _values.GetValueOrDefault(key);

    public bool Set(string key, byte[] value)
    {
        _values[key] = value;
        return true;
    }

    public void Delete(string key) => _values.Remove(key);
}

/// <summary>Returns the key itself, plus arguments, so tests can assert on what was shown.</summary>
internal sealed class KeyLocalizer : ILocalizer
{
    public string Get(string key) => key;

    string ILocalizer.Format(string key, params object?[] args) => args.Length == 0 ? key : $"{key}({string.Join(",", args)})";
}

internal sealed class FakeShell : IShell
{
    public List<(ClipContent Content, bool PlainText)> Written { get; } = [];

    public int Pastes { get; private set; }

    public int Hides { get; private set; }

    /// <summary>What the unlock dialog does: enter this passcode, or cancel when null.</summary>
    public Func<bool>? Unlock { get; set; }

    public Task WriteClipboardAsync(ClipContent content, bool plainText)
    {
        Written.Add((content, plainText));
        return Task.CompletedTask;
    }

    public Task PasteIntoPreviousAppAsync()
    {
        Pastes++;
        return Task.CompletedTask;
    }

    public void HidePanel() => Hides++;

    public Task<bool> RequestUnlockAsync() => Task.FromResult(Unlock?.Invoke() ?? false);
}

internal sealed class FakeSystem : ISystemIntegration
{
    public HashSet<string> TakenShortcuts { get; } = [];

    public Shortcut? Applied { get; private set; }

    public bool ApplyShortcut(Shortcut shortcut)
    {
        if (TakenShortcuts.Contains(CopieraApiMethods.ShortcutAccelerator(shortcut)))
        {
            return false;
        }
        Applied = shortcut;
        return true;
    }

    public Task<bool> GetLaunchAtLoginAsync() => Task.FromResult(false);

    public Task<bool> SetLaunchAtLoginAsync(bool enabled) => Task.FromResult(enabled);

    public Task<string?> PickFolderAsync() => Task.FromResult<string?>(null);
}

internal sealed class NoDeviceUnlock : IDeviceUnlock
{
    public bool IsEnabled => false;

    public Task<bool> IsAvailableAsync() => Task.FromResult(false);

    public Task<bool> EnableAsync() => Task.FromResult(false);

    public void Disable()
    {
    }

    public Task<bool> UnlockAsync() => Task.FromResult(false);
}

/// <summary>A real engine in a temporary folder.</summary>
internal sealed class TestEngine : IDisposable
{
    private readonly string _dir = Path.Combine(Path.GetTempPath(), "copiera-tests-" + Guid.NewGuid().ToString("N"));

    public TestEngine()
    {
        Directory.CreateDirectory(_dir);
        Engine = new CopieraEngine(new EngineConfig(_dir, Platform.Windows), new MemorySecrets());
        Engine.SetObserver(Events);
    }

    public CopieraEngine Engine { get; }

    public EngineEvents Events { get; } = new();

    public KeyLocalizer Text { get; } = new();

    public FakeShell Shell { get; } = new();

    public PanelViewModel Panel() => new(Engine, Events, Shell, Text);

    public SettingsViewModel Settings(FakeSystem? system = null) =>
        new(Engine, Events, Text, system ?? new FakeSystem(), new NoDeviceUnlock());

    public ClipCard Copy(string text, string? app = null)
    {
        var result = Engine.Capture(new CaptureRequest(Text: text, SourceAppId: app, SourceAppName: app));
        return result switch
        {
            CaptureResult.Saved saved => saved.Card,
            CaptureResult.Bumped bumped => bumped.Card,
            _ => throw new InvalidOperationException($"not captured: {result}"),
        };
    }

    public void Dispose()
    {
        Engine.Dispose();
        try
        {
            Directory.Delete(_dir, recursive: true);
        }
        catch (IOException)
        {
        }
    }
}
