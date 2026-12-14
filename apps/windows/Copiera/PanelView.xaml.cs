using System.ComponentModel;
using Copiera.Core;
using Copiera.Platform;
using Copiera.Presentation;
using Microsoft.UI.Input;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using Microsoft.UI.Xaml.Input;
using Windows.System;
using Windows.UI.Core;

namespace Copiera;

/// <summary>
/// The panel's content. Everything works from the keyboard: type to search, ←/→ to choose,
/// Enter to paste (Shift+Enter as plain text), Ctrl+1…9 for the first nine, Space to look
/// closer, Ctrl+P to pin, Delete to remove, Ctrl+Tab to change the filter, Esc to close.
/// </summary>
internal sealed partial class PanelView : UserControl
{
    private const string SnippetsTag = "snippets";
    private readonly PanelWindow _panel;
    private readonly Action _openSettings;
    private bool _syncingFilters;
    private bool _selectionQueued;

    public PanelView(PanelViewModel viewModel, PanelWindow panel, ILocalizer text, Action openSettings)
    {
        ViewModel = viewModel;
        Text = text;
        _panel = panel;
        _openSettings = openSettings;
        InitializeComponent();

        foreach (var filter in viewModel.Filters)
        {
            Filters.Items.Add(new SelectorBarItem { Text = text.Get(filter.LabelKey()), Tag = filter });
        }
        Filters.Items.Add(new SelectorBarItem { Text = text.Get("Filter_Snippets"), Tag = SnippetsTag });
        SyncFilters();
        UpdateEmptyText();

        viewModel.PropertyChanged += OnViewModelChanged;
        viewModel.Cards.CollectionChanged += (_, _) => QueueSelection();
        viewModel.Snippets.CollectionChanged += (_, _) => QueueSelection();
    }

    public PanelViewModel ViewModel { get; }

    public ILocalizer Text { get; }

    public void FocusCards()
    {
        ApplySelection();
        ActiveList.Focus(FocusState.Programmatic);
    }

    private ListView ActiveList => ViewModel.ShowingSnippets ? SnippetList : CardList;

    private CardViewModel? Selected =>
        !ViewModel.ShowingSnippets && ViewModel.SelectedIndex >= 0 && ViewModel.SelectedIndex < ViewModel.Cards.Count
            ? ViewModel.Cards[ViewModel.SelectedIndex]
            : null;

    private static bool IsDown(VirtualKey key) =>
        InputKeyboardSource.GetKeyStateForCurrentThread(key).HasFlag(CoreVirtualKeyStates.Down);

    // ----- View model → view ----------------------------------------------------------------------

    private void OnViewModelChanged(object? sender, PropertyChangedEventArgs e)
    {
        switch (e.PropertyName)
        {
            case nameof(PanelViewModel.SelectedIndex):
                ApplySelection();
                break;
            case nameof(PanelViewModel.Filter):
            case nameof(PanelViewModel.ShowingSnippets):
                SyncFilters();
                UpdateEmptyText();
                break;
            case nameof(PanelViewModel.IsEmpty):
            case nameof(PanelViewModel.IsSearching):
                UpdateEmptyText();
                break;
        }
    }

    private void SyncFilters()
    {
        _syncingFilters = true;
        Filters.SelectedItem = Filters.Items.FirstOrDefault(item =>
            ViewModel.ShowingSnippets ? item.Tag is SnippetsTag : item.Tag is HistoryFilter f && f == ViewModel.Filter);
        _syncingFilters = false;
    }

    private void OnFilterSelected(SelectorBar sender, SelectorBarSelectionChangedEventArgs args)
    {
        if (_syncingFilters || sender.SelectedItem is not { } item)
        {
            return;
        }
        if (item.Tag is HistoryFilter filter)
        {
            ViewModel.ShowingSnippets = false;
            ViewModel.Filter = filter;
        }
        else
        {
            ViewModel.ShowingSnippets = true;
        }
    }

    private void CycleFilter(int delta)
    {
        var count = Filters.Items.Count;
        var index = Filters.SelectedItem is { } item ? Filters.Items.IndexOf(item) : 0;
        Filters.SelectedItem = Filters.Items[(((index + delta) % count) + count) % count];
    }

    /// <summary>Lists drop their selection when items are replaced: restore it once they settle.</summary>
    private void QueueSelection()
    {
        if (_selectionQueued)
        {
            return;
        }
        _selectionQueued = true;
        DispatcherQueue.TryEnqueue(() =>
        {
            _selectionQueued = false;
            ApplySelection();
        });
    }

    private void ApplySelection()
    {
        var list = ActiveList;
        var index = ViewModel.SelectedIndex;
        if (index < 0 || index >= list.Items.Count)
        {
            return;
        }
        if (list.SelectedIndex != index)
        {
            list.SelectedIndex = index;
        }
        list.ScrollIntoView(list.SelectedItem);
    }

    private void OnSelectionChanged(object sender, SelectionChangedEventArgs e)
    {
        if (ReferenceEquals(sender, ActiveList) && ActiveList.SelectedIndex is >= 0 and var index && index != ViewModel.SelectedIndex)
        {
            ViewModel.SelectedIndex = index; // Chosen with the pointer.
        }
    }

    private void UpdateEmptyText()
    {
        var (title, body) = ViewModel switch
        {
            { ShowingSnippets: true } => (Text.Get("Empty_SnippetsTitle"), Text.Get("Empty_SnippetsBody")),
            { IsSearching: true } => (Text.Get("Empty_SearchTitle"), Text.Get("Empty_SearchBody")),
            _ => (Text.Get("Empty_HistoryTitle"), Text.Get("Empty_HistoryBody")),
        };
        EmptyTitle.Text = title;
        EmptyBody.Text = body;
    }

    private void OnCardContainerContentChanging(ListViewBase sender, ContainerContentChangingEventArgs args)
    {
        if (args.InRecycleQueue || args.Item is not CardViewModel card)
        {
            return;
        }
        AutomationProperties.SetName(args.ItemContainer, card.AccessibleName);
        if (args.ItemIndex >= ViewModel.Cards.Count - 12)
        {
            DispatcherQueue.TryEnqueue(ViewModel.LoadMore); // Not while the list is laying out.
        }
    }

    private void OnSnippetContainerContentChanging(ListViewBase sender, ContainerContentChangingEventArgs args)
    {
        if (!args.InRecycleQueue && args.Item is Snippet snippet)
        {
            AutomationProperties.SetName(args.ItemContainer, $"{snippet.Title}, {snippet.Body}");
        }
    }

    // ----- Input ---------------------------------------------------------------------------------------

    private async void OnPreviewKeyDown(object sender, KeyRoutedEventArgs e)
    {
        var ctrl = IsDown(VirtualKey.Control);
        var shift = IsDown(VirtualKey.Shift);
        var typing = SearchBox.FocusState != FocusState.Unfocused && ViewModel.Search.Length > 0;
        Func<Task>? action = null;
        switch (e.Key)
        {
            case VirtualKey.Escape when ViewModel.Search.Length > 0:
                ViewModel.Search = "";
                break;
            case VirtualKey.Escape:
                _panel.HidePanel();
                break;
            case VirtualKey.Enter:
                action = () => ViewModel.ActivateSelectedAsync(shift);
                break;
            case VirtualKey.Left when !typing:
                ViewModel.MoveSelection(-1);
                break;
            case VirtualKey.Right when !typing:
                ViewModel.MoveSelection(1);
                break;
            case >= VirtualKey.Number1 and <= VirtualKey.Number9 when ctrl:
                var number = e.Key - VirtualKey.Number1 + 1;
                action = () => ViewModel.ActivateNumberAsync(number, shift);
                break;
            case >= VirtualKey.NumberPad1 and <= VirtualKey.NumberPad9 when ctrl:
                var pad = e.Key - VirtualKey.NumberPad1 + 1;
                action = () => ViewModel.ActivateNumberAsync(pad, shift);
                break;
            case VirtualKey.F when ctrl:
                SearchBox.Focus(FocusState.Keyboard);
                SearchBox.SelectAll();
                break;
            case VirtualKey.P when ctrl && Selected is { } toPin:
                ViewModel.TogglePin(toPin);
                break;
            case VirtualKey.Delete when !typing && Selected is { } toDelete:
                ViewModel.Delete(toDelete);
                break;
            case VirtualKey.Space when SearchBox.FocusState == FocusState.Unfocused && Selected is { } toShow:
                action = () => PreviewAsync(toShow);
                break;
            case VirtualKey.Tab when ctrl:
                CycleFilter(shift ? -1 : 1);
                break;
            case (VirtualKey)0xBC when ctrl: // Ctrl+, (VK_OEM_COMMA)
                _openSettings();
                break;
            default:
                return;
        }
        e.Handled = true;
        if (action is not null)
        {
            await action();
        }
    }

    /// <summary>Typing anywhere goes to the search box.</summary>
    private void OnCharacterReceived(UIElement sender, CharacterReceivedRoutedEventArgs e)
    {
        var c = e.Character;
        if (SearchBox.FocusState != FocusState.Unfocused || char.IsControl(c) || char.IsWhiteSpace(c) || IsDown(VirtualKey.Control))
        {
            return;
        }
        ViewModel.Search += c;
        SearchBox.Focus(FocusState.Keyboard);
        SearchBox.Select(SearchBox.Text.Length, 0);
        e.Handled = true;
    }

    private async void OnCardClick(object sender, ItemClickEventArgs e)
    {
        if (e.ClickedItem is CardViewModel card)
        {
            await ViewModel.ActivateAsync(card, IsDown(VirtualKey.Shift));
        }
    }

    private async void OnSnippetClick(object sender, ItemClickEventArgs e)
    {
        if (e.ClickedItem is Snippet snippet)
        {
            await ViewModel.ActivateSnippetAsync(snippet);
        }
    }

    private void OnSettingsClick(object sender, RoutedEventArgs e) => _openSettings();

    private void OnNoticeClosed(InfoBar sender, object args) => ViewModel.Notice = null;

    // ----- Card menu ---------------------------------------------------------------------------------

    private void OnCardContextRequested(UIElement sender, ContextRequestedEventArgs e)
    {
        if ((e.OriginalSource as FrameworkElement)?.DataContext is not CardViewModel card)
        {
            return;
        }
        ViewModel.SelectedIndex = ViewModel.Cards.IndexOf(card);

        var menu = new MenuFlyout();
        Add("Menu_Paste", "", "Enter", () => ViewModel.ActivateAsync(card));
        Add("Menu_PastePlain", "", "Shift+Enter", () => ViewModel.ActivateAsync(card, alternatePlainText: true));
        Add("Menu_Show", "", "Space", () => PreviewAsync(card));
        menu.Items.Add(new MenuFlyoutSeparator());
        Add(card.IsPinned ? "Menu_Unpin" : "Menu_Pin", Glyphs.Pin, "Ctrl+P", () => Run(() => ViewModel.TogglePin(card)));
        Add("Menu_Rename", "", null, () => RenameAsync(card));
        Add(card.IsSensitive ? "Menu_NotSensitive" : "Menu_MarkSensitive", Glyphs.Lock, null, () => ViewModel.ToggleSensitiveAsync(card));
        Add("Menu_SaveSnippet", "", null, () => Run(() => ViewModel.SaveAsSnippet(card)));
        menu.Items.Add(new MenuFlyoutSeparator());
        Add("Menu_Delete", "", "Delete", () => Run(() => ViewModel.Delete(card)));

        if (e.TryGetPosition(sender, out var point))
        {
            menu.ShowAt(sender, new FlyoutShowOptions { Position = point });
        }
        else if (CardList.ContainerFromItem(card) is FrameworkElement container)
        {
            menu.ShowAt(container);
        }
        e.Handled = true;

        void Add(string key, string glyph, string? accelerator, Func<Task> action)
        {
            var item = new MenuFlyoutItem
            {
                Text = Text.Get(key),
                Icon = new FontIcon { Glyph = glyph },
                KeyboardAcceleratorTextOverride = accelerator ?? "",
            };
            item.Click += async (_, _) => await action();
            menu.Items.Add(item);
        }
    }

    private static Task Run(Action action)
    {
        action();
        return Task.CompletedTask;
    }

    private async Task RenameAsync(CardViewModel card)
    {
        var title = await Dialogs.TextAsync(XamlRoot, Text, "Rename_Title", "Rename_Placeholder", card.Card.Title ?? "");
        if (title is not null)
        {
            ViewModel.Rename(card, title);
        }
    }

    /// <summary>The whole item, hidden from screen capture while a sensitive one is shown.</summary>
    private async Task PreviewAsync(CardViewModel card)
    {
        var content = await ViewModel.ContentAsync(card);
        if (content is null)
        {
            return;
        }
        if (card.IsSensitive)
        {
            ScreenCapture.Exclude(_panel.Handle, true);
        }
        try
        {
            if (await Dialogs.PreviewAsync(XamlRoot, Text, card, content))
            {
                await ViewModel.ActivateAsync(card);
            }
        }
        finally
        {
            ScreenCapture.Exclude(_panel.Handle, false);
        }
    }
}
