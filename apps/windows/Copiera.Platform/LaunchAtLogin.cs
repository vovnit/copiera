using Microsoft.Win32;
using Windows.ApplicationModel;
using Windows.Win32;
using Windows.Win32.Foundation;

namespace Copiera.Platform;

/// <summary>
/// Starting with Windows: the MSIX StartupTask when packaged (users can see and change it in
/// Settings › Apps › Startup), the per-user Run key otherwise.
/// </summary>
public static class LaunchAtLogin
{
    /// <summary>Passed when started at login, so the app stays in the notification area.</summary>
    public const string BackgroundArgument = "--background";
    private const string TaskId = "CopieraStartup";
    private const string RunKey = @"Software\Microsoft\Windows\CurrentVersion\Run";
    private const string RunValue = "Copiera";

    public static bool IsPackaged { get; } = DetectPackage();

    public static async Task<bool> GetAsync()
    {
        if (IsPackaged)
        {
            var task = await StartupTask.GetAsync(TaskId);
            return task.State is StartupTaskState.Enabled or StartupTaskState.EnabledByPolicy;
        }
        using var key = Registry.CurrentUser.OpenSubKey(RunKey);
        return key?.GetValue(RunValue) is string;
    }

    /// <summary>Returns the resulting state: the user or policy can refuse.</summary>
    public static async Task<bool> SetAsync(bool enabled)
    {
        if (IsPackaged)
        {
            var task = await StartupTask.GetAsync(TaskId);
            if (enabled)
            {
                return await task.RequestEnableAsync() is StartupTaskState.Enabled or StartupTaskState.EnabledByPolicy;
            }
            task.Disable();
            return task.State is StartupTaskState.EnabledByPolicy;
        }
        using var key = Registry.CurrentUser.CreateSubKey(RunKey);
        if (enabled)
        {
            key.SetValue(RunValue, $"\"{Environment.ProcessPath}\" {BackgroundArgument}");
        }
        else
        {
            key.DeleteValue(RunValue, throwOnMissingValue: false);
        }
        return enabled;
    }

    private static unsafe bool DetectPackage()
    {
        uint length = 0;
        return PInvoke.GetCurrentPackageFullName(&length, null) != WIN32_ERROR.APPMODEL_ERROR_NO_PACKAGE;
    }
}
