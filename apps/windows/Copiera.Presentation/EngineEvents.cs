using Copiera.Core;

namespace Copiera.Presentation;

/// <summary>
/// Engine callbacks as .NET events, raised on the UI thread. The core calls back on whatever
/// thread made the change (a capture, a background sync), so this posts to the context it was
/// created on.
/// </summary>
public sealed class EngineEvents : EngineObserver
{
    private readonly SynchronizationContext? _context = SynchronizationContext.Current;

    public event EventHandler? HistoryChanged;

    public event EventHandler<VaultStatus>? VaultChanged;

    public event EventHandler<SyncStatus>? SyncChanged;

    void EngineObserver.HistoryChanged() => Post(() => HistoryChanged?.Invoke(this, EventArgs.Empty));

    void EngineObserver.VaultChanged(VaultStatus status) => Post(() => VaultChanged?.Invoke(this, status));

    void EngineObserver.SyncChanged(SyncStatus status) => Post(() => SyncChanged?.Invoke(this, status));

    private void Post(Action action)
    {
        if (_context is null || _context == SynchronizationContext.Current)
        {
            action();
        }
        else
        {
            _context.Post(_ => action(), null);
        }
    }
}
