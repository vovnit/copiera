using System.Runtime.InteropServices;
using Windows.Win32;
using Windows.Win32.Foundation;
using Windows.Win32.UI.Shell;
using Windows.Win32.UI.WindowsAndMessaging;

namespace Copiera.Platform;

/// <summary>An entry of the notification-area menu; a null action makes a separator.</summary>
public sealed record TrayMenuItem(string Text, Action? Action, bool Checked = false)
{
    public static TrayMenuItem Separator { get; } = new(string.Empty, null);
}

/// <summary>The notification-area icon: click opens the panel, right click shows the menu.</summary>
public sealed unsafe class TrayIcon : IDisposable
{
    private const uint CallbackMessage = PInvoke.WM_APP + 1;
    private const uint IconId = 1;
    private const uint KeySelect = PInvoke.NIN_SELECT | 0x1; // NIN_KEYSELECT
    private readonly MessageWindow _window;
    private readonly uint _taskbarCreated;
    private readonly string _iconPath;
    private HICON _icon;
    private string _tooltip;
    private bool _added;

    public TrayIcon(MessageWindow window, string iconPath, string tooltip)
    {
        _window = window;
        _iconPath = iconPath;
        _tooltip = tooltip;
        _taskbarCreated = PInvoke.RegisterWindowMessage("TaskbarCreated");
        window.AddHandler(OnMessage);
        Add();
    }

    /// <summary>Click or Enter on the icon.</summary>
    public event Action? Invoked;

    /// <summary>Builds the menu when it is opened, so labels and checks are current.</summary>
    public Func<IReadOnlyList<TrayMenuItem>>? Menu { get; set; }

    public string Tooltip
    {
        get => _tooltip;
        set
        {
            _tooltip = value;
            if (_added)
            {
                var data = Data(NOTIFY_ICON_DATA_FLAGS.NIF_TIP | NOTIFY_ICON_DATA_FLAGS.NIF_SHOWTIP);
                PInvoke.Shell_NotifyIcon(NOTIFY_ICON_MESSAGE.NIM_MODIFY, &data);
            }
        }
    }

    public void Dispose()
    {
        if (_added)
        {
            var data = Data(0);
            PInvoke.Shell_NotifyIcon(NOTIFY_ICON_MESSAGE.NIM_DELETE, &data);
            _added = false;
        }
        if (!_icon.IsNull)
        {
            PInvoke.DestroyIcon(_icon);
            _icon = HICON.Null;
        }
    }

    private void Add()
    {
        if (_icon.IsNull)
        {
            var size = PInvoke.GetSystemMetrics(SYSTEM_METRICS_INDEX.SM_CXSMICON);
            fixed (char* path = _iconPath)
            {
                _icon = (HICON)PInvoke.LoadImage(HINSTANCE.Null, path, GDI_IMAGE_TYPE.IMAGE_ICON, size, size, IMAGE_FLAGS.LR_LOADFROMFILE).Value;
            }
        }
        var data = Data(NOTIFY_ICON_DATA_FLAGS.NIF_MESSAGE | NOTIFY_ICON_DATA_FLAGS.NIF_ICON | NOTIFY_ICON_DATA_FLAGS.NIF_TIP | NOTIFY_ICON_DATA_FLAGS.NIF_SHOWTIP);
        _added = PInvoke.Shell_NotifyIcon(NOTIFY_ICON_MESSAGE.NIM_ADD, &data);
        if (_added)
        {
            data.Anonymous.uVersion = PInvoke.NOTIFYICON_VERSION_4;
            PInvoke.Shell_NotifyIcon(NOTIFY_ICON_MESSAGE.NIM_SETVERSION, &data);
        }
    }

    private NOTIFYICONDATAW Data(NOTIFY_ICON_DATA_FLAGS flags)
    {
        var data = new NOTIFYICONDATAW
        {
            cbSize = (uint)sizeof(NOTIFYICONDATAW),
            hWnd = _window.Hwnd,
            uID = IconId,
            uFlags = flags,
            uCallbackMessage = CallbackMessage,
            hIcon = _icon,
        };
        var tip = _tooltip.AsSpan(0, Math.Min(_tooltip.Length, data.szTip.Length - 1));
        tip.CopyTo(data.szTip.AsSpan());
        return data;
    }

    private bool OnMessage(WindowMessage message)
    {
        if (message.Id == _taskbarCreated)
        {
            _added = false; // Explorer restarted: the icon is gone.
            Add();
            return false;
        }
        if (message.Id != CallbackMessage)
        {
            return false;
        }
        // NOTIFYICON_VERSION_4: the event is in LOWORD(lParam), the anchor point in wParam.
        var notification = (uint)(message.LParam & 0xFFFF);
        switch (notification)
        {
            case PInvoke.NIN_SELECT:
            case KeySelect:
                Invoked?.Invoke();
                break;
            case PInvoke.WM_CONTEXTMENU:
                ShowMenu((short)(message.WParam & 0xFFFF), (short)((message.WParam >> 16) & 0xFFFF));
                break;
        }
        return true;
    }

    private void ShowMenu(int x, int y)
    {
        var items = Menu?.Invoke();
        if (items is null || items.Count == 0)
        {
            return;
        }
        var menu = PInvoke.CreatePopupMenu();
        try
        {
            for (var i = 0; i < items.Count; i++)
            {
                var item = items[i];
                if (item.Action is null)
                {
                    PInvoke.AppendMenu(menu, MENU_ITEM_FLAGS.MF_SEPARATOR, 0, (char*)null);
                    continue;
                }
                var flags = MENU_ITEM_FLAGS.MF_STRING | (item.Checked ? MENU_ITEM_FLAGS.MF_CHECKED : 0);
                fixed (char* text = item.Text)
                {
                    PInvoke.AppendMenu(menu, flags, (nuint)(i + 1), text);
                }
            }
            // Without this the menu does not close when clicking elsewhere (KB135788).
            PInvoke.SetForegroundWindow(_window.Hwnd);
            var command = PInvoke.TrackPopupMenuEx(
                menu,
                (uint)(TRACK_POPUP_MENU_FLAGS.TPM_RETURNCMD | TRACK_POPUP_MENU_FLAGS.TPM_NONOTIFY | TRACK_POPUP_MENU_FLAGS.TPM_RIGHTBUTTON | TRACK_POPUP_MENU_FLAGS.TPM_BOTTOMALIGN),
                x,
                y,
                _window.Hwnd,
                null);
            PInvoke.PostMessage(_window.Hwnd, PInvoke.WM_NULL, default, default);
            if (command.Value > 0 && command.Value <= items.Count)
            {
                items[command.Value - 1].Action?.Invoke();
            }
        }
        finally
        {
            PInvoke.DestroyMenu(menu);
        }
    }
}
