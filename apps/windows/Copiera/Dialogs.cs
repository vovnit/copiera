using Copiera.Core;
using Copiera.Presentation;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Microsoft.UI.Xaml.Media;
using Microsoft.UI.Xaml.Media.Imaging;
using Windows.System;

namespace Copiera;

/// <summary>Small dialogs, built in code so their logic stays next to their layout.</summary>
internal static class Dialogs
{
    private static ContentDialog Create(XamlRoot root, ILocalizer text, string titleKey, string? primaryKey, string closeKey = "Cancel") => new()
    {
        XamlRoot = root,
        Style = (Style)Application.Current.Resources["DefaultContentDialogStyle"],
        Title = text.Get(titleKey),
        PrimaryButtonText = primaryKey is null ? "" : text.Get(primaryKey),
        CloseButtonText = text.Get(closeKey),
        DefaultButton = primaryKey is null ? ContentDialogButton.Close : ContentDialogButton.Primary,
    };

    private static TextBlock ErrorText() => new()
    {
        Foreground = (Brush)Application.Current.Resources["SystemFillColorCriticalBrush"],
        TextWrapping = TextWrapping.Wrap,
        Visibility = Visibility.Collapsed,
    };

    private static void Show(this TextBlock error, string? message)
    {
        error.Text = message ?? "";
        error.Visibility = string.IsNullOrEmpty(message) ? Visibility.Collapsed : Visibility.Visible;
    }

    private static PasswordBox Secret(ILocalizer text, string headerKey) => new()
    {
        Header = text.Get(headerKey),
        PasswordRevealMode = PasswordRevealMode.Peek,
    };

    /// <summary>Asks for the passcode until it is right or the user cancels.</summary>
    public static async Task<bool> UnlockAsync(XamlRoot root, ILocalizer text, Func<string, Task<string?>> unlock)
    {
        var dialog = Create(root, text, "Unlock_Title", "Unlock_Button");
        var passcode = Secret(text, "Passcode");
        var error = ErrorText();
        dialog.Content = new StackPanel
        {
            Spacing = 8,
            Children = { new TextBlock { Text = text.Get("Unlock_Body"), TextWrapping = TextWrapping.Wrap }, passcode, error },
        };
        dialog.PrimaryButtonClick += async (_, args) =>
        {
            var deferral = args.GetDeferral();
            var message = await unlock(passcode.Password);
            error.Show(message);
            if (message is not null)
            {
                passcode.SelectAll();
                args.Cancel = true;
            }
            deferral.Complete();
        };
        dialog.Opened += (_, _) => passcode.Focus(FocusState.Programmatic);
        return await dialog.ShowAsync() == ContentDialogResult.Primary;
    }

    /// <summary>Sets up or changes the passcode. Returns true when it was saved.</summary>
    public static async Task<bool> PasscodeAsync(XamlRoot root, ILocalizer text, SettingsViewModel settings, bool change)
    {
        var dialog = Create(root, text, change ? "Passcode_ChangeTitle" : "Passcode_SetUpTitle", "Save");
        var current = Secret(text, "Passcode_Current");
        var passcode = Secret(text, "Passcode_New");
        var confirm = Secret(text, "Passcode_Confirm");
        var error = ErrorText();
        var panel = new StackPanel { Spacing = 8 };
        panel.Children.Add(new TextBlock { Text = text.Get("Passcode_Body"), TextWrapping = TextWrapping.Wrap });
        if (change)
        {
            panel.Children.Add(current);
        }
        panel.Children.Add(passcode);
        panel.Children.Add(confirm);
        panel.Children.Add(error);
        dialog.Content = panel;
        dialog.PrimaryButtonClick += async (_, args) =>
        {
            if (passcode.Password != confirm.Password)
            {
                error.Show(text.Get("Error_PasscodesDiffer"));
                args.Cancel = true;
                return;
            }
            var deferral = args.GetDeferral();
            var message = change
                ? await settings.ChangePasscodeAsync(current.Password, passcode.Password)
                : await settings.SetUpPasscodeAsync(passcode.Password);
            error.Show(message);
            args.Cancel = message is not null;
            deferral.Complete();
        };
        dialog.Opened += (_, _) => (change ? current : passcode).Focus(FocusState.Programmatic);
        return await dialog.ShowAsync() == ContentDialogResult.Primary;
    }

    /// <summary>Creates (empty remote) or enters (existing remote) the sync passphrase.</summary>
    public static async Task<bool> SyncPassphraseAsync(XamlRoot root, ILocalizer text, SettingsViewModel settings, RemoteState remote)
    {
        var creating = remote == RemoteState.Empty;
        var dialog = Create(root, text, creating ? "SyncPassphrase_CreateTitle" : "SyncPassphrase_EnterTitle", "Continue");
        var passphrase = Secret(text, "SyncPassphrase");
        var confirm = Secret(text, "SyncPassphrase_Confirm");
        var error = ErrorText();
        var panel = new StackPanel { Spacing = 8 };
        panel.Children.Add(new TextBlock
        {
            Text = text.Get(creating ? "SyncPassphrase_CreateBody" : "SyncPassphrase_EnterBody"),
            TextWrapping = TextWrapping.Wrap,
        });
        panel.Children.Add(passphrase);
        if (creating)
        {
            panel.Children.Add(confirm);
        }
        panel.Children.Add(error);
        dialog.Content = panel;
        dialog.PrimaryButtonClick += async (_, args) =>
        {
            if (creating && passphrase.Password != confirm.Password)
            {
                error.Show(text.Get("Error_PassphrasesDiffer"));
                args.Cancel = true;
                return;
            }
            var deferral = args.GetDeferral();
            var message = await settings.SetSyncPassphraseAsync(passphrase.Password);
            error.Show(message);
            args.Cancel = message is not null;
            deferral.Complete();
        };
        dialog.Opened += (_, _) => passphrase.Focus(FocusState.Programmatic);
        return await dialog.ShowAsync() == ContentDialogResult.Primary;
    }

    /// <summary>Creates or edits a snippet.</summary>
    public static async Task SnippetAsync(XamlRoot root, ILocalizer text, SettingsViewModel settings, Snippet? existing)
    {
        var dialog = Create(root, text, existing is null ? "Snippet_NewTitle" : "Snippet_EditTitle", "Save");
        var title = new TextBox { Header = text.Get("Snippet_Name"), Text = existing?.Title ?? "" };
        var body = new TextBox
        {
            Header = text.Get("Snippet_Text"),
            Text = existing?.Body ?? "",
            AcceptsReturn = true,
            TextWrapping = TextWrapping.Wrap,
            MinHeight = 120,
            MaxHeight = 240,
        };
        ScrollViewer.SetVerticalScrollBarVisibility(body, ScrollBarVisibility.Auto);
        var keyword = new TextBox { Header = text.Get("Snippet_Keyword"), Text = existing?.Keyword ?? "", PlaceholderText = text.Get("Snippet_KeywordPlaceholder") };
        var error = ErrorText();
        dialog.Content = new StackPanel
        {
            Spacing = 8,
            MinWidth = 420,
            Children =
            {
                title,
                body,
                new TextBlock
                {
                    Text = text.Get("Snippet_Placeholders"),
                    TextWrapping = TextWrapping.Wrap,
                    Style = (Style)Application.Current.Resources["CaptionTextBlockStyle"],
                    Foreground = (Brush)Application.Current.Resources["TextFillColorSecondaryBrush"],
                },
                keyword,
                error,
            },
        };
        dialog.PrimaryButtonClick += (_, args) =>
        {
            var message = settings.SaveSnippet(new SnippetDraft(
                Title: title.Text.Trim(),
                Body: body.Text.Replace("\r\n", "\n", StringComparison.Ordinal).Replace('\r', '\n'),
                Id: existing?.Id,
                Keyword: string.IsNullOrWhiteSpace(keyword.Text) ? null : keyword.Text.Trim(),
                Folder: existing?.Folder));
            error.Show(message);
            args.Cancel = message is not null;
        };
        dialog.Opened += (_, _) => title.Focus(FocusState.Programmatic);
        await dialog.ShowAsync();
    }

    /// <summary>Asks before something that cannot be undone.</summary>
    public static async Task<bool> ConfirmAsync(XamlRoot root, ILocalizer text, string titleKey, string bodyKey, string actionKey)
    {
        var dialog = Create(root, text, titleKey, actionKey);
        dialog.Content = new TextBlock { Text = text.Get(bodyKey), TextWrapping = TextWrapping.Wrap };
        dialog.DefaultButton = ContentDialogButton.Close;
        return await dialog.ShowAsync() == ContentDialogResult.Primary;
    }

    /// <summary>A single line of text, or null when cancelled.</summary>
    public static async Task<string?> TextAsync(XamlRoot root, ILocalizer text, string titleKey, string placeholderKey, string value)
    {
        var dialog = Create(root, text, titleKey, "Save");
        var box = new TextBox { Text = value, PlaceholderText = text.Get(placeholderKey) };
        dialog.Content = box;
        dialog.Opened += (_, _) =>
        {
            box.Focus(FocusState.Programmatic);
            box.SelectAll();
        };
        return await dialog.ShowAsync() == ContentDialogResult.Primary ? box.Text : null;
    }

    /// <summary>The full item. Returns true when the user chose to paste it.</summary>
    public static async Task<bool> PreviewAsync(XamlRoot root, ILocalizer text, CardViewModel card, ClipContent content)
    {
        var dialog = Create(root, text, "Preview_Title", "Menu_Paste", "Close");
        dialog.Title = card.Card.Title ?? card.Label;
        UIElement body;
        if (content.ImagePath is { } image)
        {
            body = new Image { Source = new BitmapImage(new Uri(image)), Stretch = Stretch.Uniform };
        }
        else
        {
            var lines = content.Text ?? string.Join(Environment.NewLine, content.Files);
            body = new TextBlock
            {
                Text = lines,
                TextWrapping = TextWrapping.Wrap,
                IsTextSelectionEnabled = true,
                FontFamily = Bind.Font(card.IsCode),
            };
        }
        dialog.Content = new ScrollViewer { Content = body, MaxHeight = 480, HorizontalScrollBarVisibility = ScrollBarVisibility.Disabled };
        return await dialog.ShowAsync() == ContentDialogResult.Primary;
    }

    /// <summary>Records a new global shortcut. Returns it, or null when cancelled or reset.</summary>
    public static async Task<Shortcut?> ShortcutAsync(XamlRoot root, ILocalizer text, Func<Shortcut, string> label)
    {
        var dialog = Create(root, text, "Shortcut_Title", "Save");
        dialog.SecondaryButtonText = text.Get("Shortcut_Reset");
        dialog.IsPrimaryButtonEnabled = false;
        var preview = new TextBlock
        {
            Text = text.Get("Shortcut_Prompt"),
            Style = (Style)Application.Current.Resources["SubtitleTextBlockStyle"],
            HorizontalAlignment = HorizontalAlignment.Center,
        };
        var hint = new TextBlock { Text = text.Get("Shortcut_Hint"), TextWrapping = TextWrapping.Wrap, Foreground = (Brush)Application.Current.Resources["TextFillColorSecondaryBrush"] };
        var area = new Border { Padding = new Thickness(24), IsTabStop = true, Child = preview, MinWidth = 360 };
        dialog.Content = new StackPanel { Spacing = 12, Children = { area, hint } };

        Shortcut? recorded = null;
        dialog.PreviewKeyDown += (_, e) =>
        {
            if (e.Key is VirtualKey.Escape or VirtualKey.Tab || (e.Key == VirtualKey.Enter && recorded is not null))
            {
                return; // Keep the dialog's own keys.
            }
            e.Handled = true;
            if (ShortcutKeys.FromKey(e.Key) is { } key && ShortcutKeys.Current(key) is { } shortcut)
            {
                recorded = shortcut;
                preview.Text = label(shortcut);
                dialog.IsPrimaryButtonEnabled = true;
            }
        };
        dialog.Opened += (_, _) => area.Focus(FocusState.Programmatic);
        return await dialog.ShowAsync() switch
        {
            ContentDialogResult.Primary => recorded,
            ContentDialogResult.Secondary => CopieraApiMethods.DefaultSettings().Shortcut,
            _ => null,
        };
    }
}
