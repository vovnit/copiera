using System.Security.Cryptography;
using System.Text;
using Copiera.Core;

namespace Copiera.Platform;

/// <summary>
/// Secrets for the engine (the database key, sync keys, the WebDAV password), encrypted with DPAPI
/// for the current Windows user and stored as files in the app's local state.
/// </summary>
public sealed class DpapiSecretStore(string directory) : SecretStore
{
    public byte[]? Get(string key)
    {
        try
        {
            return ProtectedData.Unprotect(File.ReadAllBytes(PathFor(key)), Entropy(key), DataProtectionScope.CurrentUser);
        }
        catch (Exception e) when (e is FileNotFoundException or DirectoryNotFoundException or CryptographicException)
        {
            return null;
        }
    }

    public bool Set(string key, byte[] value)
    {
        try
        {
            Directory.CreateDirectory(directory);
            var path = PathFor(key);
            var temporary = path + ".tmp";
            File.WriteAllBytes(temporary, ProtectedData.Protect(value, Entropy(key), DataProtectionScope.CurrentUser));
            File.Move(temporary, path, overwrite: true);
            return true;
        }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or CryptographicException)
        {
            return false;
        }
    }

    public void Delete(string key)
    {
        try
        {
            File.Delete(PathFor(key));
        }
        catch (IOException)
        {
        }
    }

    // Hashed names keep key names out of the file system; the key as entropy stops swapping files.
    private string PathFor(string key) =>
        Path.Combine(directory, Convert.ToHexStringLower(SHA256.HashData(Encoding.UTF8.GetBytes(key)))[..32] + ".bin");

    private static byte[] Entropy(string key) => Encoding.UTF8.GetBytes("copiera:" + key);
}
