using System.Security.Cryptography;
using System.Text;

namespace ExoLauncher.Services;

internal static class AppleMusicUserToken
{
    internal const string FileName = "apple-music-user-token.bin";
    private static readonly Lock Gate = new();

    private static string StorePath => Path.Combine(PathHelper.AppDataDir, FileName);

    internal static string? Read()
    {
        lock (Gate) return ReadUnlocked(StorePath);
    }

    private static string? ReadUnlocked(string path)
    {
        try
        {
            if (!File.Exists(path)) return null;
            var bytes = ExoDpapi.Unprotect(File.ReadAllBytes(path));
            try
            {
                var token = Encoding.UTF8.GetString(bytes);
                return token.Length is > 20 and < 2048 && !token.Any(char.IsWhiteSpace) ? token : null;
            }
            finally { CryptographicOperations.ZeroMemory(bytes); }
        }
        catch (Exception ex)
        {
            AppLog.Warn("Apple Music sign-in could not be read: " + ex.GetType().Name);
            return null;
        }
    }

    internal static bool Save(string token)
    {
        if (string.IsNullOrWhiteSpace(token) || token.Length > 2048 || token.Any(char.IsWhiteSpace)) return false;
        lock (Gate)
        {
            var bytes = Encoding.UTF8.GetBytes(token);
            try
            {
                Directory.CreateDirectory(PathHelper.AppDataDir);
                var tmp = StorePath + ".tmp";
                File.WriteAllBytes(tmp, ExoDpapi.Protect(bytes));
                try { SecretFileAcl.RestrictToCurrentUser(tmp); }
                catch (Exception aclEx) { AppLog.Debug("Apple Music sign-in ACL: " + aclEx.GetType().Name); }
                File.Move(tmp, StorePath, overwrite: true);
                return true;
            }
            catch (Exception ex)
            {
                AppLog.Warn("Apple Music sign-in could not be saved: " + ex.GetType().Name);
                return false;
            }
            finally { CryptographicOperations.ZeroMemory(bytes); }
        }
    }

    internal static void Clear()
    {
        lock (Gate)
        {
            try { DeletionGate.DeleteFile(StorePath); }
            catch (Exception ex) { AppLog.Warn("Apple Music sign-in could not be removed: " + ex.GetType().Name); }
        }
    }
}
