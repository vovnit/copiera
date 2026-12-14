using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.Input.KeyboardAndMouse;

namespace Copiera.Platform;

/// <summary>Returns focus to the app the panel was opened over and pastes there.</summary>
public static class Paster
{
    private static readonly VIRTUAL_KEY[] HeldModifiers =
    [
        VIRTUAL_KEY.VK_SHIFT, VIRTUAL_KEY.VK_MENU, VIRTUAL_KEY.VK_LWIN, VIRTUAL_KEY.VK_RWIN, VIRTUAL_KEY.VK_CONTROL,
    ];

    /// <summary>The window to paste into: call before the panel takes focus.</summary>
    public static nint ForegroundWindow() => PInvoke.GetForegroundWindow();

    /// <summary>Activates <paramref name="target"/> and sends Ctrl+V.</summary>
    /// <remarks>Windows blocks input into apps running as administrator (UIPI) unless Copiera is too.</remarks>
    public static async Task PasteAsync(nint target)
    {
        var window = (HWND)target;
        if (!window.IsNull && PInvoke.IsWindow(window))
        {
            PInvoke.SetForegroundWindow(window);
        }
        await Task.Delay(40); // Let the target process the activation first.
        SendCtrlV();
    }

    private static unsafe void SendCtrlV()
    {
        Span<INPUT> inputs = stackalloc INPUT[HeldModifiers.Length + 4];
        var count = 0;
        // Shift is still down after Shift+Enter, which would turn Ctrl+V into Ctrl+Shift+V.
        foreach (var key in HeldModifiers)
        {
            if (PInvoke.GetAsyncKeyState((int)key) < 0)
            {
                inputs[count++] = Key(key, up: true);
            }
        }
        inputs[count++] = Key(VIRTUAL_KEY.VK_CONTROL, up: false);
        inputs[count++] = Key(VIRTUAL_KEY.VK_V, up: false);
        inputs[count++] = Key(VIRTUAL_KEY.VK_V, up: true);
        inputs[count++] = Key(VIRTUAL_KEY.VK_CONTROL, up: true);
        fixed (INPUT* p = inputs)
        {
            PInvoke.SendInput((uint)count, p, sizeof(INPUT));
        }
    }

    private static INPUT Key(VIRTUAL_KEY key, bool up)
    {
        var input = new INPUT { type = INPUT_TYPE.INPUT_KEYBOARD };
        input.Anonymous.ki = new KEYBDINPUT
        {
            wVk = key,
            wScan = (ushort)PInvoke.MapVirtualKey((uint)key, MAP_VIRTUAL_KEY_TYPE.MAPVK_VK_TO_VSC),
            dwFlags = up ? KEYBD_EVENT_FLAGS.KEYEVENTF_KEYUP : 0,
        };
        return input;
    }
}
