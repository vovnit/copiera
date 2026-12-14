using Copiera.Core;

namespace Copiera.Presentation.Tests;

public sealed class PanelViewModelTests : IDisposable
{
    private readonly TestEngine _t = new();

    public void Dispose() => _t.Dispose();

    [Fact]
    public void Opening_shows_newest_first_and_selects_it()
    {
        _t.Copy("first");
        _t.Copy("https://example.com/page");
        var panel = _t.Panel();

        panel.Opened();

        Assert.Equal(["https://example.com/page", "first"], panel.Cards.Select(c => c.Body));
        Assert.Equal(0, panel.SelectedIndex);
        Assert.Equal("example.com", panel.Cards[0].Hint);
        Assert.Equal("Category_Link", panel.Cards[0].Label);
    }

    [Fact]
    public void Filters_narrow_the_cards()
    {
        _t.Copy("plain words");
        _t.Copy("#3B5BDB");
        _t.Copy("fn main() {\n    println!(\"hi\");\n}");
        var panel = _t.Panel();
        panel.Opened();

        panel.Filter = HistoryFilter.Colors;

        var card = Assert.Single(panel.Cards);
        Assert.True(card.IsColor);
        Assert.Equal("#3B5BDB", card.ColorHex);
        Assert.True(panel.IsSearching);

        panel.Filter = HistoryFilter.Code;
        Assert.True(Assert.Single(panel.Cards).IsCode);
    }

    [Fact]
    public async Task Activating_copies_marks_used_and_pastes()
    {
        _t.Copy("older");
        _t.Copy("newer");
        var panel = _t.Panel();
        panel.Opened();

        await panel.ActivateAsync(panel.Cards[1]);

        var (content, plain) = Assert.Single(_t.Shell.Written);
        Assert.Equal("older", content.Text);
        Assert.False(plain);
        Assert.Equal(1, _t.Shell.Pastes);
        panel.Reload();
        Assert.Equal("older", panel.Cards[0].Body); // used items move to the front
    }

    [Fact]
    public async Task Shift_inverts_plain_text_and_paste_directly_can_be_off()
    {
        _t.Copy("text");
        _t.Engine.UpdateSettings(_t.Engine.Settings() with { PasteDirectly = false });
        var panel = _t.Panel();
        panel.Opened();

        await panel.ActivateNumberAsync(1, alternatePlainText: true);

        Assert.True(Assert.Single(_t.Shell.Written).PlainText);
        Assert.Equal(0, _t.Shell.Pastes);
        Assert.Equal(1, _t.Shell.Hides);
    }

    [Fact]
    public async Task Sensitive_items_are_masked_and_need_the_passcode()
    {
        _t.Engine.VaultSetup("correct horse");
        _t.Engine.VaultLock();
        _t.Copy("4242 4242 4242 4242");
        var panel = _t.Panel();
        panel.Opened();
        var card = Assert.Single(panel.Cards);

        Assert.True(card.IsSensitive);
        Assert.True(card.IsLocked);
        Assert.DoesNotContain("4242 4242", card.Body);
        Assert.DoesNotContain("4242 4242", card.AccessibleName);

        _t.Shell.Unlock = null; // user cancels
        await panel.ActivateAsync(card);
        Assert.Empty(_t.Shell.Written);

        _t.Shell.Unlock = () =>
        {
            _t.Engine.VaultUnlock("correct horse");
            return true;
        };
        await panel.ActivateAsync(card);
        Assert.Equal("4242 4242 4242 4242", Assert.Single(_t.Shell.Written).Content.Text);
        Assert.True(Assert.Single(_t.Shell.Written).Content.Sensitive);
    }

    [Fact]
    public async Task Unlocking_reports_wrong_passcodes()
    {
        _t.Engine.VaultSetup("correct horse");
        _t.Engine.VaultLock();
        var panel = _t.Panel();

        Assert.Equal("Error_WrongPasscode", await panel.UnlockAsync("wrong horse"));
        Assert.Null(await panel.UnlockAsync("correct horse"));
        Assert.Equal(VaultState.Unlocked, _t.Engine.VaultStatus().State);
    }

    [Fact]
    public void Pin_delete_and_snippet_actions()
    {
        _t.Copy("keep me");
        _t.Copy("drop me");
        var panel = _t.Panel();
        panel.Opened();

        panel.TogglePin(panel.Cards.Single(c => c.Body == "keep me"));
        panel.Delete(panel.Cards.Single(c => c.Body == "drop me"));
        panel.Reload();

        var card = Assert.Single(panel.Cards);
        Assert.True(card.IsPinned);

        panel.SaveAsSnippet(card);
        Assert.Equal("Notice_SnippetSaved", panel.Notice);
        panel.ShowingSnippets = true;
        Assert.Equal("keep me", Assert.Single(panel.Snippets).Body);
    }

    [Fact]
    public async Task Snippets_expand_placeholders()
    {
        _t.Copy("Alex");
        var snippet = _t.Engine.SaveSnippet(new SnippetDraft(Title: "Greeting", Body: "Hello {{clipboard}}!"));
        var panel = _t.Panel();
        panel.Opened();

        await panel.ActivateSnippetAsync(snippet);

        Assert.Equal("Hello Alex!", Assert.Single(_t.Shell.Written).Content.Text);
    }

    [Fact]
    public void Selection_stays_in_range()
    {
        _t.Copy("a");
        _t.Copy("b");
        var panel = _t.Panel();
        panel.Opened();

        panel.MoveSelection(5);
        Assert.Equal(1, panel.SelectedIndex);
        panel.MoveSelection(-9);
        Assert.Equal(0, panel.SelectedIndex);
    }

    [Fact]
    public void Relative_times()
    {
        var text = new KeyLocalizer();
        var now = DateTimeOffset.Now;
        Assert.Equal("Time_JustNow", Formatting.RelativeTime(now.AddSeconds(-5).ToUnixTimeMilliseconds(), now, text));
        Assert.Equal("Time_Minutes(5)", Formatting.RelativeTime(now.AddMinutes(-5).ToUnixTimeMilliseconds(), now, text));
    }
}
