using System.Collections.ObjectModel;
using CommunityToolkit.Mvvm.ComponentModel;
using Copiera.Core;

namespace Copiera.Presentation;

/// <summary>
/// The bottom panel: search, filters, the strip of cards (or snippets) and what happens when one
/// is chosen. Engine calls are fast (SQLite) and run inline; only unlocking and syncing, which
/// can take long, go through async services.
/// </summary>
public sealed partial class PanelViewModel : ObservableObject
{
    private const uint PageSize = 60;

    private readonly ICopieraEngine _engine;
    private readonly IShell _shell;
    private readonly ILocalizer _text;
    private readonly TimeProvider _time;
    private PageCursor? _next;
    private bool _stale = true;
    private CancellationTokenSource? _searchDelay;

    public PanelViewModel(ICopieraEngine engine, EngineEvents events, IShell shell, ILocalizer text, TimeProvider? time = null)
    {
        _engine = engine;
        _shell = shell;
        _text = text;
        _time = time ?? TimeProvider.System;
        events.HistoryChanged += (_, _) =>
        {
            if (IsOpen)
            {
                Reload();
            }
            else
            {
                _stale = true;
            }
        };
    }

    public ObservableCollection<CardViewModel> Cards { get; } = [];

    public ObservableCollection<Snippet> Snippets { get; } = [];

    public IReadOnlyList<HistoryFilter> Filters { get; } = Enum.GetValues<HistoryFilter>();

    [ObservableProperty]
    public partial string Search { get; set; } = "";

    [ObservableProperty]
    public partial HistoryFilter Filter { get; set; }

    [ObservableProperty]
    public partial bool ShowingSnippets { get; set; }

    [ObservableProperty]
    public partial int SelectedIndex { get; set; } = -1;

    /// <summary>A short message for an InfoBar (errors, "Saved as snippet").</summary>
    [ObservableProperty]
    public partial string? Notice { get; set; }

    public bool IsOpen { get; private set; }

    public bool IsEmpty => ShowingSnippets ? Snippets.Count == 0 : Cards.Count == 0;

    public bool IsSearching => !string.IsNullOrWhiteSpace(Search) || Filter != HistoryFilter.All;

    partial void OnSearchChanged(string value)
    {
        OnPropertyChanged(nameof(IsSearching));
        // Typing fast shouldn't query on every keystroke.
        _searchDelay?.Cancel();
        _searchDelay = new CancellationTokenSource();
        var token = _searchDelay.Token;
        _ = Task.Delay(TimeSpan.FromMilliseconds(80), _time, token).ContinueWith(
            _ => Reload(),
            token,
            TaskContinuationOptions.OnlyOnRanToCompletion,
            SynchronizationContext.Current is null ? TaskScheduler.Current : TaskScheduler.FromCurrentSynchronizationContext());
    }

    partial void OnFilterChanged(HistoryFilter value)
    {
        OnPropertyChanged(nameof(IsSearching));
        Reload();
    }

    partial void OnShowingSnippetsChanged(bool value) => Reload();

    /// <summary>The panel is about to show: start from the newest item, all categories.</summary>
    public void Opened()
    {
        IsOpen = true;
        Notice = null;
        var reset = Search.Length > 0 || Filter != HistoryFilter.All || ShowingSnippets;
        Search = "";
        Filter = HistoryFilter.All;
        ShowingSnippets = false;
        if (_stale || reset)
        {
            Reload();
        }
        SelectedIndex = Cards.Count > 0 ? 0 : -1;
    }

    public void Closed() => IsOpen = false;

    public void Reload()
    {
        _stale = false;
        try
        {
            if (ShowingSnippets)
            {
                Replace(Snippets, _engine.Snippets(string.IsNullOrWhiteSpace(Search) ? null : Search.Trim()));
                SelectedIndex = Snippets.Count > 0 ? 0 : -1;
            }
            else
            {
                var page = _engine.History(Filter.ToQuery(Search, PageSize));
                var now = _time.GetUtcNow();
                Replace(Cards, page.Cards.Select(card => new CardViewModel(card, _text, now)));
                _next = page.Next;
                SelectedIndex = Cards.Count > 0 ? 0 : -1;
            }
        }
        catch (CopieraException error)
        {
            Notice = Formatting.Describe(error, _text);
        }
        OnPropertyChanged(nameof(IsEmpty));
    }

    /// <summary>Appends the next page; called when the strip scrolls near its end.</summary>
    public void LoadMore()
    {
        if (ShowingSnippets || _next is not { } cursor)
        {
            return;
        }
        _next = null;
        try
        {
            var page = _engine.History(Filter.ToQuery(Search, PageSize, cursor));
            var now = _time.GetUtcNow();
            foreach (var card in page.Cards)
            {
                Cards.Add(new CardViewModel(card, _text, now));
            }
            _next = page.Next;
        }
        catch (CopieraException error)
        {
            Notice = Formatting.Describe(error, _text);
        }
    }

    // ----- Choosing an item --------------------------------------------------------------

    /// <summary>
    /// Copies the item and, when "paste directly" is on, pastes it into the app the user was in.
    /// <paramref name="alternatePlainText"/> (Shift) inverts the plain-text preference.
    /// </summary>
    public async Task ActivateAsync(CardViewModel card, bool alternatePlainText = false)
    {
        var content = await ContentAsync(card);
        if (content is null)
        {
            return;
        }
        var settings = _engine.Settings();
        await _shell.WriteClipboardAsync(content, settings.PastePlainText ^ alternatePlainText);
        Try(() => _engine.MarkUsed(card.Id));
        if (settings.PasteDirectly)
        {
            await _shell.PasteIntoPreviousAppAsync();
        }
        else
        {
            _shell.HidePanel();
        }
    }

    /// <summary>Ctrl+1…9: the Nth visible item.</summary>
    public Task ActivateNumberAsync(int number, bool alternatePlainText = false)
    {
        if (ShowingSnippets)
        {
            return number >= 1 && number <= Snippets.Count ? ActivateSnippetAsync(Snippets[number - 1]) : Task.CompletedTask;
        }
        return number >= 1 && number <= Cards.Count ? ActivateAsync(Cards[number - 1], alternatePlainText) : Task.CompletedTask;
    }

    public Task ActivateSelectedAsync(bool alternatePlainText = false)
    {
        if (ShowingSnippets)
        {
            return SelectedIndex >= 0 && SelectedIndex < Snippets.Count ? ActivateSnippetAsync(Snippets[SelectedIndex]) : Task.CompletedTask;
        }
        return SelectedIndex >= 0 && SelectedIndex < Cards.Count ? ActivateAsync(Cards[SelectedIndex], alternatePlainText) : Task.CompletedTask;
    }

    public async Task ActivateSnippetAsync(Snippet snippet)
    {
        var now = _time.GetUtcNow();
        var offset = (int)TimeZoneInfo.Local.GetUtcOffset(now).TotalMinutes;
        // {{clipboard}}: the newest text item is what's on the clipboard (Copiera saved it).
        var newest = Try(() => _engine.History(new HistoryQuery(Limit: 1)))?.Cards.FirstOrDefault();
        var clipboard = newest is { Sensitive: null, Category: not (Category.Image or Category.File) }
            ? Try(() => _engine.Content(newest.Id))?.Text
            : null;
        var expansion = Try(() => _engine.ExpandSnippet(snippet.Id, clipboard, now.ToUnixTimeMilliseconds(), offset));
        if (expansion is null)
        {
            return;
        }
        await _shell.WriteClipboardAsync(new ClipContent(expansion.Text, null, null, [], false), plainText: true);
        if (_engine.Settings().PasteDirectly)
        {
            await _shell.PasteIntoPreviousAppAsync();
        }
        else
        {
            _shell.HidePanel();
        }
    }

    /// <summary>Full content, unlocking the vault first when the item is encrypted.</summary>
    public async Task<ClipContent?> ContentAsync(CardViewModel card)
    {
        try
        {
            return _engine.Content(card.Id);
        }
        catch (CopieraException.VaultLocked)
        {
            if (!await _shell.RequestUnlockAsync())
            {
                return null;
            }
            return Try(() => _engine.Content(card.Id));
        }
        catch (CopieraException error)
        {
            Notice = Formatting.Describe(error, _text);
            return null;
        }
    }

    /// <summary>Opens the vault with the passcode, off the UI thread. Null or an error message.</summary>
    public async Task<string?> UnlockAsync(string passcode)
    {
        try
        {
            await Task.Run(() => _engine.VaultUnlock(passcode));
            return null;
        }
        catch (CopieraException error)
        {
            return Formatting.Describe(error, _text);
        }
    }

    // ----- Item actions --------------------------------------------------------------------

    public void TogglePin(CardViewModel card) => Try(() => _engine.SetPinned(card.Id, !card.IsPinned));

    public void Delete(CardViewModel card)
    {
        var index = Cards.IndexOf(card);
        Try(() => _engine.Delete(card.Id));
        if (index >= 0 && Cards.Count > 0)
        {
            SelectedIndex = Math.Min(index, Cards.Count - 1);
        }
    }

    public void Rename(CardViewModel card, string? title) =>
        Try(() => _engine.Rename(card.Id, string.IsNullOrWhiteSpace(title) ? null : title.Trim()));

    public async Task ToggleSensitiveAsync(CardViewModel card)
    {
        // Unmarking an encrypted item decrypts it, which needs the vault open.
        if (card.IsLocked && !await _shell.RequestUnlockAsync())
        {
            return;
        }
        Try(() => _engine.SetSensitive(card.Id, !card.IsSensitive));
    }

    public void SaveAsSnippet(CardViewModel card)
    {
        if (Try(() => _engine.SnippetFromClip(card.Id)) is not null)
        {
            Notice = _text.Get("Notice_SnippetSaved");
        }
    }

    public void MoveSelection(int delta)
    {
        var count = ShowingSnippets ? Snippets.Count : Cards.Count;
        if (count > 0)
        {
            SelectedIndex = Math.Clamp(SelectedIndex + delta, 0, count - 1);
        }
    }

    // ----- Helpers -----------------------------------------------------------------------------

    private T? Try<T>(Func<T> action)
        where T : class
    {
        try
        {
            return action();
        }
        catch (CopieraException error)
        {
            Notice = Formatting.Describe(error, _text);
            return null;
        }
    }

    private void Try(Action action)
    {
        try
        {
            action();
        }
        catch (CopieraException error)
        {
            Notice = Formatting.Describe(error, _text);
        }
    }

    private static void Replace<T>(ObservableCollection<T> target, IEnumerable<T> items)
    {
        target.Clear();
        foreach (var item in items)
        {
            target.Add(item);
        }
    }
}
