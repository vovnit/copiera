using Copiera.Core;

namespace Copiera.Presentation;

/// <summary>What the panel needs from the app around it.</summary>
public interface IShell
{
    /// <summary>Puts an item on the system clipboard (marked private when sensitive).</summary>
    Task WriteClipboardAsync(ClipContent content, bool plainText);

    /// <summary>Hides the panel, gives focus back to the previous app and pastes there.</summary>
    Task PasteIntoPreviousAppAsync();

    /// <summary>Hides the panel without pasting (the item is already on the clipboard).</summary>
    void HidePanel();

    /// <summary>Asks for the passcode (or Windows Hello). True once the vault is open.</summary>
    Task<bool> RequestUnlockAsync();
}

/// <summary>Localized strings (resw on Windows), so view models stay UI-framework neutral.</summary>
public interface ILocalizer
{
    string Get(string key);

    string Format(string key, params object?[] args) => string.Format(System.Globalization.CultureInfo.CurrentCulture, Get(key), args);

    /// <summary>
    /// Formats <c>{key}_One</c>, <c>_Few</c>, <c>_Many</c> or <c>_Other</c> with <paramref name="count"/> as
    /// <c>{0}</c>, by the plural rules of the UI language. Falls back to <c>{key}_Other</c> when a
    /// language has no string for the form.
    /// </summary>
    string Plural(string key, long count)
    {
        var name = $"{key}_{PluralRules.Select(System.Globalization.CultureInfo.CurrentUICulture, count)}";
        return Format(Get(name) == name ? $"{key}_Other" : name, count);
    }
}

/// <summary>Biometric / Windows Hello unlock of the vault.</summary>
public interface IDeviceUnlock
{
    Task<bool> IsAvailableAsync();

    bool IsEnabled { get; }

    /// <summary>Asks the user to verify and stores the vault's device key behind Windows Hello.</summary>
    Task<bool> EnableAsync();

    void Disable();

    /// <summary>Asks the user to verify and opens the vault. False if cancelled or unavailable.</summary>
    Task<bool> UnlockAsync();
}

/// <summary>Settings the core stores but the OS applies.</summary>
public interface ISystemIntegration
{
    /// <summary>Registers the global shortcut; false if another app already owns it.</summary>
    bool ApplyShortcut(Shortcut shortcut);

    Task<bool> GetLaunchAtLoginAsync();

    /// <summary>Returns the resulting state (the user or policy may refuse).</summary>
    Task<bool> SetLaunchAtLoginAsync(bool enabled);

    /// <summary>Lets the user pick a folder for folder sync; null if cancelled.</summary>
    Task<string?> PickFolderAsync();
}
