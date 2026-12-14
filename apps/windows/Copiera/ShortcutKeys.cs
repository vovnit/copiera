using Copiera.Core;
using Microsoft.UI.Input;
using Windows.System;
using Windows.UI.Core;

namespace Copiera;

/// <summary>Turns a key press into the core's shortcut names.</summary>
internal static class ShortcutKeys
{
    public static string? FromKey(VirtualKey key) => key switch
    {
        >= VirtualKey.A and <= VirtualKey.Z => ((char)key).ToString(),
        >= VirtualKey.Number0 and <= VirtualKey.Number9 => ((char)key).ToString(),
        >= VirtualKey.F1 and <= VirtualKey.F24 => $"F{key - VirtualKey.F1 + 1}",
        VirtualKey.Space => "Space",
        VirtualKey.Insert => "Insert",
        VirtualKey.Home => "Home",
        VirtualKey.End => "End",
        VirtualKey.PageUp => "PageUp",
        VirtualKey.PageDown => "PageDown",
        _ => null, // Modifiers alone, and punctuation that moves between layouts.
    };

    /// <summary>The key with the modifiers held now; null without Ctrl, Alt or Win (Shift alone is typing).</summary>
    public static Shortcut? Current(string key)
    {
        var shortcut = new Shortcut(
            Key: key,
            Primary: IsDown(VirtualKey.Control),
            Shift: IsDown(VirtualKey.Shift),
            Alt: IsDown(VirtualKey.Menu),
            Control: false,
            Meta: IsDown(VirtualKey.LeftWindows) || IsDown(VirtualKey.RightWindows));
        return shortcut.Primary || shortcut.Alt || shortcut.Meta ? shortcut : null;
    }

    private static bool IsDown(VirtualKey key) =>
        InputKeyboardSource.GetKeyStateForCurrentThread(key).HasFlag(CoreVirtualKeyStates.Down);
}
