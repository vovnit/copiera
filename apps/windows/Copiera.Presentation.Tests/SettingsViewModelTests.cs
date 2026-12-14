using Copiera.Core;

namespace Copiera.Presentation.Tests;

public sealed class SettingsViewModelTests : IDisposable
{
    private readonly TestEngine _t = new();

    public void Dispose() => _t.Dispose();

    [Fact]
    public void Changes_are_saved_immediately()
    {
        var settings = _t.Settings();

        settings.RetentionIndex = (int)Retention.Week;
        settings.PastePlainText = true;
        settings.MaxItemsIndex = Array.IndexOf(SettingsViewModel.MaxItemsChoices, 0u);
        settings.AddExcludedApp("secret-tool.exe");

        var saved = _t.Engine.Settings();
        Assert.Equal(Retention.Week, saved.Retention);
        Assert.True(saved.PastePlainText);
        Assert.Equal(0u, saved.MaxItems);
        Assert.Contains("secret-tool.exe", saved.ExcludedApps);
        Assert.Equal("Unlimited", settings.MaxItemsOptions[settings.MaxItemsIndex]);
    }

    [Fact]
    public void A_taken_shortcut_is_refused_and_the_old_one_kept()
    {
        var system = new FakeSystem();
        system.TakenShortcuts.Add("Primary+Alt+V");
        var settings = _t.Settings(system);

        var error = settings.SetShortcut(CopieraApiMethods.ParseShortcut("Ctrl+Alt+V")!);

        Assert.Equal("Error_ShortcutTaken", error);
        Assert.Equal("V", _t.Engine.Settings().Shortcut.Key);
        Assert.True(_t.Engine.Settings().Shortcut.Shift);
        Assert.Null(settings.SetShortcut(CopieraApiMethods.ParseShortcut("Ctrl+Shift+Space")!));
        Assert.Equal("Space", _t.Engine.Settings().Shortcut.Key);
    }

    [Fact]
    public async Task Passcode_setup_validates_and_updates_vault_state()
    {
        var settings = _t.Settings();
        Assert.False(settings.HasPasscode);

        Assert.Equal("Error_WeakPasscode", await settings.SetUpPasscodeAsync("123"));
        Assert.Null(await settings.SetUpPasscodeAsync("long enough"));

        settings.Vault = _t.Engine.VaultStatus();
        Assert.True(settings.HasPasscode);
        Assert.True(settings.IsUnlocked);
        settings.Lock();
        settings.Vault = _t.Engine.VaultStatus();
        Assert.False(settings.IsUnlocked);
    }

    [Fact]
    public async Task Folder_sync_asks_for_a_new_passphrase_then_syncs()
    {
        var folder = Directory.CreateTempSubdirectory("copiera-sync-");
        try
        {
            var settings = _t.Settings();
            settings.ProviderIndex = 2; // Folder
            _t.Engine.UpdateSettings(_t.Engine.Settings() with { Sync = _t.Engine.Settings().Sync with { FolderPath = folder.FullName } });
            settings = _t.Settings();
            _t.Copy("synced text");

            Assert.True(settings.IsFolder);
            Assert.Equal(RemoteState.Empty, await settings.SyncNowAsync());
            Assert.Equal("Error_WeakPasscode", await settings.SetSyncPassphraseAsync("short"));
            Assert.Null(await settings.SetSyncPassphraseAsync("a long sync passphrase"));
            Assert.Null(await settings.SyncNowAsync());
            Assert.NotEmpty(Directory.GetFiles(folder.FullName, "*.seg", SearchOption.AllDirectories));
        }
        finally
        {
            folder.Delete(recursive: true);
        }
    }

    [Fact]
    public void Snippets_can_be_created_and_deleted()
    {
        var settings = _t.Settings();

        Assert.Null(settings.SaveSnippet(new SnippetDraft(Title: "Address", Body: "1 Rue de Paris")));
        var snippet = Assert.Single(settings.Snippets);
        settings.DeleteSnippet(snippet);

        Assert.Empty(settings.Snippets);
    }
}
