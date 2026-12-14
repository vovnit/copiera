using System.Reflection;
using Copiera.Core;
using Copiera.Presentation;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.System;

namespace Copiera;

/// <summary>Settings, laid out like Windows Settings: a page per area, a card per option.</summary>
internal sealed partial class SettingsView : UserControl
{
    private readonly ILocalizer _text;

    public SettingsView(SettingsViewModel viewModel, ILocalizer text)
    {
        ViewModel = viewModel;
        _text = text;
        InitializeComponent();

        foreach (var key in new[] { "Sync_Off", "Sync_WebDav", "Sync_Folder" })
        {
            ProviderBox.Items.Add(text.Get(key));
        }
        VersionCard.Description = text.Format("About_Versions", AppVersion(), viewModel.CoreVersion);
        Nav.SelectedItem = Nav.MenuItems[0];
        Loaded += async (_, _) => await viewModel.LoadSystemStateAsync();
    }

    public SettingsViewModel ViewModel { get; }

    public UIElement TitleBar => TitleBarArea;

    public void ShowShortcutTaken()
    {
        Nav.SelectedItem = Nav.MenuItems[0];
        ShortcutError.IsOpen = true;
    }

    private static string AppVersion()
    {
        var version = Assembly.GetExecutingAssembly().GetCustomAttribute<AssemblyInformationalVersionAttribute>()?.InformationalVersion ?? "";
        var plus = version.IndexOf('+', StringComparison.Ordinal);
        return plus < 0 ? version : version[..plus];
    }

    private void OnNavigate(NavigationView sender, NavigationViewSelectionChangedEventArgs args)
    {
        if (args.SelectedItem is not NavigationViewItem item)
        {
            return;
        }
        var tag = (string)item.Tag;
        foreach (var page in new FrameworkElement[] { GeneralPage, HistoryPage, PrivacyPage, SyncPage, SnippetsPage, AboutPage })
        {
            page.Visibility = page.Name == tag + "Page" ? Visibility.Visible : Visibility.Collapsed;
        }
        PageTitle.Text = item.Content as string ?? "";
        Scroller.ChangeView(null, 0, null, disableAnimation: true);
    }

    private async Task ShowErrorAsync(string? message)
    {
        if (message is null)
        {
            return;
        }
        var dialog = new ContentDialog
        {
            XamlRoot = XamlRoot,
            Style = (Style)Application.Current.Resources["DefaultContentDialogStyle"],
            Title = _text.Get("Error_Title"),
            Content = message,
            CloseButtonText = _text.Get("Close"),
        };
        await dialog.ShowAsync();
    }

    // ----- General ------------------------------------------------------------------------------------

    private async void OnShortcutClick(object sender, RoutedEventArgs e)
    {
        if (await Dialogs.ShortcutAsync(XamlRoot, _text, ViewModel.LabelFor) is { } shortcut)
        {
            var error = ViewModel.SetShortcut(shortcut);
            ShortcutError.IsOpen = error is not null;
        }
    }

    private async void OnLaunchAtLoginToggled(object sender, RoutedEventArgs e)
    {
        var toggle = (ToggleSwitch)sender;
        if (toggle.IsOn != ViewModel.LaunchAtLogin)
        {
            await ViewModel.SetLaunchAtLoginAsync(toggle.IsOn);
            toggle.IsOn = ViewModel.LaunchAtLogin; // Windows may refuse (disabled in Task Manager).
        }
    }

    // ----- History ------------------------------------------------------------------------------------

    private void OnAddApp(object sender, RoutedEventArgs e)
    {
        ViewModel.AddExcludedApp(NewApp.Text);
        NewApp.Text = "";
    }

    private void OnNewAppKeyDown(object sender, KeyRoutedEventArgs e)
    {
        if (e.Key == VirtualKey.Enter)
        {
            OnAddApp(sender, e);
            e.Handled = true;
        }
    }

    private void OnRemoveApp(object sender, RoutedEventArgs e) => ViewModel.RemoveExcludedApp((string)((FrameworkElement)sender).Tag);

    private async void OnClearHistory(object sender, RoutedEventArgs e)
    {
        if (await Dialogs.ConfirmAsync(XamlRoot, _text, "Confirm_ClearTitle", "Confirm_ClearBody", "ClearButton/Content"))
        {
            await ShowErrorAsync(ViewModel.ClearHistory());
        }
    }

    // ----- Privacy ------------------------------------------------------------------------------------

    private async void OnSetUpPasscode(object sender, RoutedEventArgs e) => await Dialogs.PasscodeAsync(XamlRoot, _text, ViewModel, change: false);

    private async void OnChangePasscode(object sender, RoutedEventArgs e) => await Dialogs.PasscodeAsync(XamlRoot, _text, ViewModel, change: true);

    private void OnLock(object sender, RoutedEventArgs e) => ViewModel.Lock();

    private async void OnHelloToggled(object sender, RoutedEventArgs e)
    {
        var toggle = (ToggleSwitch)sender;
        if (toggle.IsOn == ViewModel.DeviceUnlockEnabled)
        {
            return;
        }
        if (toggle.IsOn && !ViewModel.IsUnlocked && !await Dialogs.UnlockAsync(XamlRoot, _text, ViewModel.UnlockAsync))
        {
            toggle.IsOn = false; // Turning it on stores the vault key, which needs the vault open.
            return;
        }
        await ViewModel.SetDeviceUnlockAsync(toggle.IsOn);
        toggle.IsOn = ViewModel.DeviceUnlockEnabled;
    }

    private async void OnResetVault(object sender, RoutedEventArgs e)
    {
        if (await Dialogs.ConfirmAsync(XamlRoot, _text, "Confirm_ResetTitle", "Confirm_ResetBody", "ResetButton/Content"))
        {
            await ShowErrorAsync(ViewModel.ResetVault());
        }
    }

    // ----- Sync ------------------------------------------------------------------------------------------

    private void OnWebDavPasswordLostFocus(object sender, RoutedEventArgs e)
    {
        ViewModel.SetWebDavPassword(WebDavPassword.Password);
        WebDavPassword.Password = ""; // Stored in the DPAPI store; never shown again.
    }

    private async void OnPickFolder(object sender, RoutedEventArgs e) => await ViewModel.PickFolderAsync();

    private async void OnSyncNow(object sender, RoutedEventArgs e)
    {
        var button = (Button)sender;
        button.IsEnabled = false;
        try
        {
            if (await ViewModel.SyncNowAsync() is { } remote)
            {
                await Dialogs.SyncPassphraseAsync(XamlRoot, _text, ViewModel, remote);
            }
        }
        finally
        {
            button.IsEnabled = true;
        }
    }

    // ----- Snippets ------------------------------------------------------------------------------------

    private async void OnNewSnippet(object sender, RoutedEventArgs e) => await Dialogs.SnippetAsync(XamlRoot, _text, ViewModel, null);

    private async void OnEditSnippet(object sender, RoutedEventArgs e) =>
        await Dialogs.SnippetAsync(XamlRoot, _text, ViewModel, (Snippet)((FrameworkElement)sender).Tag);

    private void OnDeleteSnippet(object sender, RoutedEventArgs e) => ViewModel.DeleteSnippet((Snippet)((FrameworkElement)sender).Tag);

    // ----- About ----------------------------------------------------------------------------------------

    private async void OnOpenSource(object sender, RoutedEventArgs e) =>
        await Launcher.LaunchUriAsync(new Uri("https://github.com/vovnit/copiera"));
}
