using Copiera.Core;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.Input.KeyboardAndMouse;

namespace Copiera.Platform;

/// <summary>The system-wide shortcut that opens the panel (RegisterHotKey).</summary>
public sealed class HotKeyService : IDisposable
{
    private readonly MessageWindow _window;
    private int _id;
    private Shortcut? _current;

    public HotKeyService(MessageWindow window)
    {
        _window = window;
        window.AddHandler(message =>
        {
            if (message.Id != PInvoke.WM_HOTKEY || (int)message.WParam != _id)
            {
                return false;
            }
            Pressed?.Invoke();
            return true;
        });
    }

    public event Action? Pressed;

    /// <summary>
    /// Registers <paramref name="shortcut"/>, keeping the previous one if another app owns it.
    /// </summary>
    public bool Register(Shortcut shortcut)
    {
        if (shortcut == _current)
        {
            return true;
        }
        if (VirtualKey(shortcut.Key) is not { } vk)
        {
            return false;
        }
        var modifiers = HOT_KEY_MODIFIERS.MOD_NOREPEAT;
        if (shortcut.Primary || shortcut.Control)
        {
            modifiers |= HOT_KEY_MODIFIERS.MOD_CONTROL;
        }
        if (shortcut.Shift)
        {
            modifiers |= HOT_KEY_MODIFIERS.MOD_SHIFT;
        }
        if (shortcut.Alt)
        {
            modifiers |= HOT_KEY_MODIFIERS.MOD_ALT;
        }
        if (shortcut.Meta)
        {
            modifiers |= HOT_KEY_MODIFIERS.MOD_WIN;
        }

        // Register the new one before releasing the old one, so a failure loses nothing.
        var id = _id == 1 ? 2 : 1;
        if (!PInvoke.RegisterHotKey(_window.Hwnd, id, modifiers, vk))
        {
            return false;
        }
        Unregister();
        _id = id;
        _current = shortcut;
        return true;
    }

    public void Dispose() => Unregister();

    private void Unregister()
    {
        if (_id != 0)
        {
            PInvoke.UnregisterHotKey(_window.Hwnd, _id);
            _id = 0;
            _current = null;
        }
    }

    /// <summary>Maps the core's key names to virtual-key codes for the current keyboard layout.</summary>
    internal static uint? VirtualKey(string key)
    {
        if (key.Length == 1 && char.IsAsciiLetterOrDigit(key[0]))
        {
            return char.ToUpperInvariant(key[0]); // VK_A…VK_Z and VK_0…VK_9 follow the key labels.
        }
        if (key.Length > 1 && key[0] == 'F' && int.TryParse(key.AsSpan(1), out var n) && n is >= 1 and <= 24)
        {
            return (uint)(VIRTUAL_KEY.VK_F1 + (ushort)(n - 1));
        }
        return key switch
        {
            "Space" => (uint)VIRTUAL_KEY.VK_SPACE,
            "Tab" => (uint)VIRTUAL_KEY.VK_TAB,
            "Insert" => (uint)VIRTUAL_KEY.VK_INSERT,
            "Home" => (uint)VIRTUAL_KEY.VK_HOME,
            "End" => (uint)VIRTUAL_KEY.VK_END,
            "PageUp" => (uint)VIRTUAL_KEY.VK_PRIOR,
            "PageDown" => (uint)VIRTUAL_KEY.VK_NEXT,
            "Comma" => (uint)VIRTUAL_KEY.VK_OEM_COMMA,
            "Period" => (uint)VIRTUAL_KEY.VK_OEM_PERIOD,
            // Punctuation moves between layouts (AZERTY, ЙЦУКЕН): ask the active one.
            "Grave" => ForCharacter('`'),
            "Slash" => ForCharacter('/'),
            "Semicolon" => ForCharacter(';'),
            _ => null,
        };
    }

    private static uint? ForCharacter(char c)
    {
        var result = PInvoke.VkKeyScanEx(c, PInvoke.GetKeyboardLayout(0));
        return result == -1 ? null : (uint)(result & 0xFF);
    }
}
