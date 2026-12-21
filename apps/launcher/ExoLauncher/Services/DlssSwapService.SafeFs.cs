using System.Collections.Concurrent;
using System.Runtime.InteropServices;
using System.Security.AccessControl;
using System.Security.Cryptography;
using System.Security.Principal;
using System.Text;
using System.Text.Json;
using Microsoft.Win32.SafeHandles;

namespace ExoLauncher.Services;

public sealed partial class DlssSwapService
{
    internal const string PermissionDeniedMessage = "Exo does not have permission to modify files in this folder.";
    internal const string ElevatedWritableMessage = "Exo cannot modify upscaler files while running as administrator on a user-writable folder. Run Exo normally and try again.";
    internal const string CorruptedBackupMessage = "The saved original backup is corrupted or modified, so Exo left this file alone.";

    private const uint GenericRead = 0x80000000;
    private const uint GenericWrite = 0x40000000;
    private const uint DeleteAccess = 0x00010000;
    private const uint FileReadAttributes = 0x00000080;
    private const uint FileWriteAttributes = 0x00000100;
    private const uint ShareNone = 0;
    private const uint FileShareRead = 0x00000001;
    private const uint FileShareAll = 0x00000007;
    private const uint CreateNew = 1;
    private const uint OpenExisting = 3;
    private const uint FileAttributeNormal = 0x00000080;
    private const uint FileFlagOpenReparsePoint = 0x00200000;
    private const uint FileBasicInfoClass = 0;
    private const uint FileRenameInfoClass = 3;
    private const uint FileDispositionInfoClass = 4;
    private const uint FileRenameInfoExClass = 22;
    private const uint FileRenameFlagReplaceIfExists = 0x00000001;
    private const uint FileRenameFlagPosixSemantics = 0x00000002;
    private const string TrustedInstallerSid = "S-1-5-80-956008885-3418522649-1831038044-1853292631-2271478464";

    private static readonly ConcurrentDictionary<string, OriginalBackupStore> OriginalStores = new(StringComparer.OrdinalIgnoreCase);

    internal sealed record OriginalRecord(string Sha256, long Size, string FileName);

    internal sealed class OriginalBackupStore(string path)
    {
        private readonly string _path = Path.GetFullPath(path);
        private readonly object _gate = new();
        private Dictionary<string, OriginalRecord>? _records;

        private static string KeyFor(string dest) =>
            FinalPath.Of(dest) ?? Path.GetFullPath(dest);

        internal OriginalRecord? TryGet(string dest)
        {
            lock (_gate)
            {
                EnsureLoaded();
                var full = Path.GetFullPath(dest);
                if (_records!.TryGetValue(KeyFor(dest), out var hit)) return hit;
                return _records.TryGetValue(full, out hit) ? hit : null;
            }
        }

        internal void Record(string dest, string sha256, long size, string fileName)
        {
            if (!IsSha256(sha256) || size <= 0) return;
            lock (_gate)
            {
                EnsureLoaded();
                var key = KeyFor(dest);
                _records![key] = new OriginalRecord(sha256.ToLowerInvariant(), size, fileName);
                SaveLocked();
            }
        }

        internal void Remove(string dest)
        {
            lock (_gate)
            {
                EnsureLoaded();
                var removed = _records!.Remove(KeyFor(dest));
                removed |= _records.Remove(Path.GetFullPath(dest));
                if (removed) SaveLocked();
            }
        }

        private void EnsureLoaded()
        {
            if (_records is not null) return;
            _records = new Dictionary<string, OriginalRecord>(StringComparer.OrdinalIgnoreCase);
            try
            {
                if (!File.Exists(_path)) return;
                var parsed = JsonSerializer.Deserialize<Dictionary<string, OriginalRecord>>(File.ReadAllText(_path));
                if (parsed is null) return;
                foreach (var (k, v) in parsed)
                {
                    if (!string.IsNullOrWhiteSpace(k) && v is not null && IsSha256(v.Sha256) && v.Size > 0 && IsSafeDllName(v.FileName))
                        _records[k] = v;
                }
            }
            catch (Exception ex)
            {
                AppLog.Debug("Upscaler original backup index unreadable: " + ex.GetType().Name);
            }
        }

        private void SaveLocked()
        {
            try
            {
                Directory.CreateDirectory(Path.GetDirectoryName(_path)!);
                AtomicFile.WriteAllText(_path, JsonSerializer.Serialize(_records));
            }
            catch (Exception ex)
            {
                AppLog.Warn("Upscaler original backup index write failed: " + ex.GetType().Name);
            }
        }
    }

    internal OriginalBackupStore CurrentOriginalStore() => OriginalStoreFor(CacheRootPath);

    private static OriginalBackupStore OriginalStoreFor(string cacheRoot)
    {
        var path = Path.GetFullPath(Path.Combine(cacheRoot, "originals-v1.json"));
        return OriginalStores.GetOrAdd(path, static p => new OriginalBackupStore(p));
    }

    internal static bool IsSafeGamePath(string root, string candidate)
    {
        if (string.IsNullOrWhiteSpace(root) || string.IsNullOrWhiteSpace(candidate)) return false;
        if (HasAlternateDataStream(candidate) || !IsUnderRoot(root, candidate)) return false;
        try
        {
            var fullRoot = Path.TrimEndingDirectorySeparator(Path.GetFullPath(root));
            var fullCandidate = Path.GetFullPath(candidate);
            if (!HasNoReparsePointsToDriveRoot(fullCandidate) || !HasNoReparsePointsToDriveRoot(fullRoot))
                return false;
            var finalRoot = FinalPath.Of(fullRoot);
            var finalCandidate = FinalPath.Of(fullCandidate);
            if (finalRoot is null || finalCandidate is null) return false;
            return IsUnderRoot(finalRoot, finalCandidate);
        }
        catch
        {
            return false;
        }
    }

    internal static bool IsSafeGamePathForCreation(string root, string candidate)
    {
        if (string.IsNullOrWhiteSpace(root) || string.IsNullOrWhiteSpace(candidate)) return false;
        if (HasAlternateDataStream(candidate) || !IsUnderRoot(root, candidate)) return false;
        try
        {
            var fullRoot = Path.TrimEndingDirectorySeparator(Path.GetFullPath(root));
            var fullCandidate = Path.GetFullPath(candidate);
            var parent = Path.GetDirectoryName(fullCandidate);
            if (string.IsNullOrEmpty(parent) || !Directory.Exists(parent)) return false;
            if (!HasNoReparsePointsToDriveRoot(fullRoot) || !HasNoReparsePointsToDriveRoot(parent))
                return false;
            var finalRoot = FinalPath.Of(fullRoot);
            var finalParent = FinalPath.Of(parent);
            if (finalRoot is null || finalParent is null) return false;
            var trimmedRoot = Path.TrimEndingDirectorySeparator(finalRoot);
            var trimmedParent = Path.TrimEndingDirectorySeparator(finalParent);
            if (!trimmedParent.Equals(trimmedRoot, StringComparison.OrdinalIgnoreCase) && !IsUnderRoot(trimmedRoot, trimmedParent))
                return false;
            if (File.Exists(fullCandidate) || Directory.Exists(fullCandidate))
            {
                if ((File.GetAttributes(fullCandidate) & FileAttributes.ReparsePoint) != 0) return false;
                var finalCandidate = FinalPath.Of(fullCandidate);
                if (finalCandidate is null || !IsUnderRoot(trimmedRoot, finalCandidate)) return false;
            }
            return true;
        }
        catch
        {
            return false;
        }
    }

    private static bool HasNoReparsePointsToDriveRoot(string fullPath)
    {
        var current = Path.TrimEndingDirectorySeparator(fullPath);
        while (!string.IsNullOrEmpty(current))
        {
            if (File.Exists(current) || Directory.Exists(current))
            {
                if ((File.GetAttributes(current) & FileAttributes.ReparsePoint) != 0)
                    return false;
            }
            else
            {
                return false;
            }
            var parent = Path.GetDirectoryName(current);
            if (string.IsNullOrEmpty(parent) || parent.Equals(current, StringComparison.OrdinalIgnoreCase))
                break;
            current = Path.TrimEndingDirectorySeparator(parent);
        }
        return true;
    }

    private const uint FilePersistentAcls = 0x00000008;
    private const uint GenericWriteBit = 0x40000000;
    private const uint GenericAllBit = 0x10000000;

    internal static bool HasAlternateDataStream(string path)
    {
        var start = 0;
        if (path.StartsWith(@"\\?\UNC\", StringComparison.OrdinalIgnoreCase))
            start = 8;
        else if (path.StartsWith(@"\\?\", StringComparison.Ordinal) || path.StartsWith(@"\\.\", StringComparison.Ordinal))
            start = 4;
        if (path.Length >= start + 2 && char.IsAsciiLetter(path[start]) && path[start + 1] == ':')
            start += 2;
        return path.IndexOf(':', start) >= 0;
    }

    internal static bool IsProcessElevated()
    {
        if (!OperatingSystem.IsWindows()) return false;
        try
        {
            using var identity = WindowsIdentity.GetCurrent();
            return new WindowsPrincipal(identity).IsInRole(WindowsBuiltInRole.Administrator);
        }
        catch
        {
            return true;
        }
    }

    internal static bool VolumeSupportsPersistentAcls(string path)
    {
        if (!OperatingSystem.IsWindows() || string.IsNullOrWhiteSpace(path)) return false;
        try
        {
            var full = Path.GetFullPath(path);
            var queryPath = FinalPath.Extended(full) ?? full;
            var volume = new char[Math.Max(queryPath.Length + 16, 260)];
            if (!GetVolumePathNameW(queryPath, volume, (uint)volume.Length))
                return false;
            var nul = Array.IndexOf(volume, '\0');
            var volumeRoot = nul >= 0 ? new string(volume, 0, nul) : new string(volume);
            if (string.IsNullOrWhiteSpace(volumeRoot)) return false;
            if (!GetVolumeInformationW(volumeRoot, null, 0, IntPtr.Zero, IntPtr.Zero, out var fsFlags, null, 0))
                return false;
            return (fsFlags & FilePersistentAcls) != 0;
        }
        catch
        {
            return false;
        }
    }

    internal static bool IsSecurityDescriptorWritableByNonAdmins(RawSecurityDescriptor rawSd)
    {
        if (rawSd.Owner is null || !IsPrivilegedAdminSid(rawSd.Owner)) return true;
        if ((rawSd.ControlFlags & ControlFlags.DiscretionaryAclPresent) == 0 || rawSd.DiscretionaryAcl is null)
            return true;
        if (rawSd.DiscretionaryAcl.Count == 0) return true;

        const uint writeMask = (uint)(
            FileSystemRights.Write |
            FileSystemRights.WriteData |
            FileSystemRights.CreateFiles |
            FileSystemRights.CreateDirectories |
            FileSystemRights.AppendData |
            FileSystemRights.WriteExtendedAttributes |
            FileSystemRights.WriteAttributes |
            FileSystemRights.Delete |
            FileSystemRights.DeleteSubdirectoriesAndFiles |
            FileSystemRights.ChangePermissions |
            FileSystemRights.TakeOwnership) | GenericWriteBit | GenericAllBit;

        var allowCount = 0;
        foreach (var ace in rawSd.DiscretionaryAcl)
        {
            if (ace is not CommonAce common)
                return true;
            if (common.AceType != AceType.AccessAllowed)
                continue;
            allowCount++;
            if (((uint)common.AccessMask & writeMask) == 0)
                continue;
            var sid = common.SecurityIdentifier;
            if (sid is null) return true;
            if ((common.AceFlags & AceFlags.InheritOnly) != 0 && sid.IsWellKnown(WellKnownSidType.CreatorOwnerSid))
                continue;
            if (!IsPrivilegedAdminSid(sid))
                return true;
        }
        return allowCount == 0;
    }

    internal static bool IsDirectoryWritableByNonAdmins(string dirPath)
    {
        if (!OperatingSystem.IsWindows() || string.IsNullOrWhiteSpace(dirPath)) return true;
        try
        {
            var info = new DirectoryInfo(dirPath);
            if (!info.Exists) return true;
            if (!VolumeSupportsPersistentAcls(info.FullName)) return true;
            var sd = info.GetAccessControl(AccessControlSections.Access | AccessControlSections.Owner);
            var rawSd = new RawSecurityDescriptor(sd.GetSecurityDescriptorBinaryForm(), 0);
            if (IsSecurityDescriptorWritableByNonAdmins(rawSd)) return true;
            var rules = sd.GetAccessRules(includeExplicit: true, includeInherited: true, typeof(SecurityIdentifier));
            return rules.Count == 0;
        }
        catch
        {
            return true;
        }
    }

    private static bool IsPrivilegedAdminSid(SecurityIdentifier sid) =>
        sid.IsWellKnown(WellKnownSidType.LocalSystemSid) ||
        sid.IsWellKnown(WellKnownSidType.BuiltinAdministratorsSid) ||
        sid.IsWellKnown(WellKnownSidType.AccountAdministratorSid) ||
        string.Equals(sid.Value, TrustedInstallerSid, StringComparison.OrdinalIgnoreCase);

    internal string? ElevationRefusalFor(string directoryPath) =>
        IsElevatedCheck() && NonAdminWritableCheck(directoryPath) ? ElevatedWritableMessage : null;

    internal string? ElevationRefusalFor(string root, string directoryPath)
    {
        if (!IsElevatedCheck()) return null;
        try
        {
            var fullRoot = Path.TrimEndingDirectorySeparator(Path.GetFullPath(root));
            var fullDir = Path.TrimEndingDirectorySeparator(Path.GetFullPath(directoryPath));
            if (!fullDir.Equals(fullRoot, StringComparison.OrdinalIgnoreCase) && !IsUnderRoot(fullRoot, fullDir))
                return ElevatedWritableMessage;

            var current = fullDir;
            while (!string.IsNullOrEmpty(current))
            {
                if (NonAdminWritableCheck(current))
                    return ElevatedWritableMessage;
                if (current.Equals(fullRoot, StringComparison.OrdinalIgnoreCase))
                    return null;
                var parent = Path.GetDirectoryName(current);
                if (string.IsNullOrEmpty(parent) || parent.Equals(current, StringComparison.OrdinalIgnoreCase))
                    return ElevatedWritableMessage;
                current = Path.TrimEndingDirectorySeparator(parent);
            }
            return ElevatedWritableMessage;
        }
        catch
        {
            return ElevatedWritableMessage;
        }
    }

    internal static string AccessDeniedMessageFor(string? path) =>
        !string.IsNullOrWhiteSpace(path) && IsStoreLockedPath(path)
            ? StoreLockedMessage
            : PermissionDeniedMessage;

    private static int Win32HResult(int error) => unchecked((int)(0x80070000u | (uint)error));

    private static bool IsStoreLockedPath(string path) =>
        IsWindowsAppsPath(path) || path.Replace('/', '\\').Contains("\\XboxGames\\", StringComparison.OrdinalIgnoreCase);

    private static SafeFileHandle CreateExclusiveStaged(string root, string targetPath, string suffixTag, out string stagedPath)
    {
        if (!IsSafeGamePathForCreation(root, targetPath))
            throw new IOException(OutsideGameMessage);
        var finalRoot = FinalPath.Of(root) ?? throw new IOException(OutsideGameMessage);
        stagedPath = targetPath + suffixTag + Guid.NewGuid().ToString("N")[..16];
        var openStaged = FinalPath.Extended(stagedPath) ?? stagedPath;
        var handle = CreateFileW(
            openStaged,
            GenericRead | GenericWrite | DeleteAccess,
            ShareNone,
            0,
            CreateNew,
            FileAttributeNormal | FileFlagOpenReparsePoint,
            0);
        if (handle.IsInvalid)
        {
            var err = Marshal.GetLastWin32Error();
            handle.Dispose();
            if (err == 5) throw new UnauthorizedAccessException(AccessDeniedMessageFor(targetPath));
            throw new IOException($"Could not create staged file (error {err}).", Win32HResult(err));
        }
        var finalStaged = FinalPath.Of(handle);
        if (finalStaged is null || !IsUnderRoot(finalRoot, finalStaged))
        {
            TryMarkDeleteOnClose(handle);
            handle.Dispose();
            throw new IOException(OutsideGameMessage);
        }
        return handle;
    }

    private static void AtomicRenameHandle(SafeFileHandle handle, string root, string targetPath, bool overwrite)
    {
        if (!IsSafeGamePathForCreation(root, targetPath))
            throw new IOException(OutsideGameMessage);
        if (overwrite && File.Exists(targetPath))
            ClearReadOnlySafe(root, targetPath);

        var flags = overwrite ? (FileRenameFlagReplaceIfExists | FileRenameFlagPosixSemantics) : 0u;
        if (TrySetRenameInfo(handle, FileRenameInfoExClass, flags, targetPath, out var err))
            return;

        if (err is 1 or 50 or 87 or 124)
        {
            if (TrySetRenameInfo(handle, FileRenameInfoClass, overwrite ? 1u : 0u, targetPath, out err))
                return;
        }

        if (err == 5) throw new UnauthorizedAccessException(AccessDeniedMessageFor(targetPath));
        throw new IOException($"Could not replace file (error {err}).", Win32HResult(err));
    }

    private static bool TrySetRenameInfo(SafeFileHandle handle, uint infoClass, uint flagsOrReplace, string targetPath, out int error)
    {
        var renameTarget = FinalPath.Extended(targetPath) ?? targetPath;
        var nameBytes = Encoding.Unicode.GetBytes(renameTarget);
        const int headerBytes = 20;
        var totalSize = headerBytes + nameBytes.Length + 2;
        var buffer = Marshal.AllocHGlobal(totalSize);
        try
        {
            for (var i = 0; i < headerBytes; i++) Marshal.WriteByte(buffer, i, 0);
            Marshal.WriteInt32(buffer, 0, unchecked((int)flagsOrReplace));
            Marshal.WriteIntPtr(buffer, 8, IntPtr.Zero);
            Marshal.WriteInt32(buffer, 16, nameBytes.Length);
            Marshal.Copy(nameBytes, 0, IntPtr.Add(buffer, headerBytes), nameBytes.Length);
            Marshal.WriteInt16(buffer, headerBytes + nameBytes.Length, 0);

            if (SetFileInformationByHandle(handle, infoClass, buffer, (uint)totalSize))
            {
                error = 0;
                return true;
            }
            error = Marshal.GetLastWin32Error();
            return false;
        }
        finally
        {
            Marshal.FreeHGlobal(buffer);
        }
    }

    private static void TryMarkDeleteOnClose(SafeFileHandle handle)
    {
        try
        {
            var info = new FileDispositionInfo { DeleteFile = 1 };
            var ptr = Marshal.AllocHGlobal(Marshal.SizeOf<FileDispositionInfo>());
            try
            {
                Marshal.StructureToPtr(info, ptr, false);
                _ = SetFileInformationByHandle(handle, FileDispositionInfoClass, ptr, (uint)Marshal.SizeOf<FileDispositionInfo>());
            }
            finally { Marshal.FreeHGlobal(ptr); }
        }
        catch { }
    }

    private static void ClearReadOnlySafe(string root, string path)
    {
        if (!IsSafeGamePath(root, path)) return;
        try
        {
            var finalRoot = FinalPath.Of(root);
            if (finalRoot is null) return;
            var openPath = FinalPath.Extended(path) ?? path;
            using var handle = CreateFileW(
                openPath,
                FileReadAttributes | FileWriteAttributes,
                FileShareAll,
                0,
                OpenExisting,
                FileFlagOpenReparsePoint,
                0);
            if (handle.IsInvalid) return;
            var finalPath = FinalPath.Of(handle);
            if (finalPath is null || !IsUnderRoot(finalRoot, finalPath)) return;
            var info = new FileBasicInfo();
            var size = (uint)Marshal.SizeOf<FileBasicInfo>();
            var ptr = Marshal.AllocHGlobal((int)size);
            try
            {
                if (!GetFileInformationByHandleEx(handle, FileBasicInfoClass, ptr, size)) return;
                info = Marshal.PtrToStructure<FileBasicInfo>(ptr);
                if ((info.FileAttributes & (uint)FileAttributes.ReparsePoint) != 0) return;
                if ((info.FileAttributes & (uint)FileAttributes.ReadOnly) == 0) return;
                var updated = new FileBasicInfo { FileAttributes = info.FileAttributes & ~(uint)FileAttributes.ReadOnly };
                if (updated.FileAttributes == 0) updated.FileAttributes = FileAttributeNormal;
                Marshal.StructureToPtr(updated, ptr, false);
                _ = SetFileInformationByHandle(handle, FileBasicInfoClass, ptr, size);
            }
            finally { Marshal.FreeHGlobal(ptr); }
        }
        catch { }
    }

    internal static bool ProbeWritableSafe(string root, string path)
    {
        if (!IsSafeGamePath(root, path)) return false;
        var finalRoot = FinalPath.Of(root);
        if (finalRoot is null) return false;
        var openPath = FinalPath.Extended(path) ?? path;
        using var handle = CreateFileW(openPath, GenericWrite, FileShareRead, 0, OpenExisting, FileFlagOpenReparsePoint, 0);
        if (handle.IsInvalid) return false;
        var finalPath = FinalPath.Of(handle);
        return finalPath is not null && IsUnderRoot(finalRoot, finalPath);
    }

    private static void WriteStreamToDestAtomic(
        string root,
        string dest,
        FileStream verifiedSource,
        long expectedSize,
        string expectedSha256,
        Func<bool>? runningBeforeRename)
    {
        if (!IsSafeGamePath(root, dest))
            throw new IOException(OutsideGameMessage);
        using var stagedHandle = CreateExclusiveStaged(root, dest, ".exo-new-", out _);
        var renamed = false;
        try
        {
            verifiedSource.Position = 0;
            using var sha = IncrementalHash.CreateHash(HashAlgorithmName.SHA256);
            var buffer = new byte[128 * 1024];
            long total = 0;
            int read;
            while ((read = verifiedSource.Read(buffer, 0, buffer.Length)) > 0)
            {
                sha.AppendData(buffer, 0, read);
                WriteAllToHandle(stagedHandle, buffer.AsSpan(0, read));
                total += read;
                if (total > expectedSize)
                    throw new IOException("The source file changed size while copying.");
            }
            var actualSha = Convert.ToHexString(sha.GetHashAndReset());
            if (total != expectedSize || !actualSha.Equals(expectedSha256, StringComparison.OrdinalIgnoreCase))
                throw new IOException("The staged file did not match its verified hash.");
            if (!FlushFileBuffers(stagedHandle))
                throw new IOException("Could not flush staged file to disk.");
            if (runningBeforeRename is not null && runningBeforeRename())
                throw new GameRunningException();
            AtomicRenameHandle(stagedHandle, root, dest, overwrite: true);
            renamed = true;
        }
        finally
        {
            if (!renamed) TryMarkDeleteOnClose(stagedHandle);
        }
    }

    private static void SafeCopyFileAtomic(string root, string fromPath, string targetPath, bool overwrite, out string sha256, out long size)
    {
        if (!IsSafeGamePath(root, fromPath) || !IsSafeGamePathForCreation(root, targetPath))
            throw new IOException(OutsideGameMessage);
        using var sourceStream = new FileStream(fromPath, FileMode.Open, FileAccess.Read, FileShare.Read);
        var finalRoot = FinalPath.Of(root) ?? throw new IOException(OutsideGameMessage);
        var finalFrom = FinalPath.Of(sourceStream.SafeFileHandle);
        if (finalFrom is null || !IsUnderRoot(finalRoot, finalFrom))
            throw new IOException(OutsideGameMessage);

        using var stagedHandle = CreateExclusiveStaged(root, targetPath, ".exo-tmp-", out _);
        var renamed = false;
        try
        {
            using var sha = IncrementalHash.CreateHash(HashAlgorithmName.SHA256);
            var buffer = new byte[128 * 1024];
            long total = 0;
            int read;
            while ((read = sourceStream.Read(buffer, 0, buffer.Length)) > 0)
            {
                sha.AppendData(buffer, 0, read);
                WriteAllToHandle(stagedHandle, buffer.AsSpan(0, read));
                total += read;
            }
            sha256 = Convert.ToHexString(sha.GetHashAndReset());
            size = total;
            if (!FlushFileBuffers(stagedHandle))
                throw new IOException(NoBackupMessage);
            if (!overwrite && File.Exists(targetPath))
                return;
            AtomicRenameHandle(stagedHandle, root, targetPath, overwrite);
            renamed = true;
        }
        finally
        {
            if (!renamed) TryMarkDeleteOnClose(stagedHandle);
        }
    }

    private static void SafeWriteBytesAtomic(string root, string targetPath, ReadOnlySpan<byte> bytes, bool overwrite, Func<bool>? runningBeforeRename = null)
    {
        using var stagedHandle = CreateExclusiveStaged(root, targetPath, ".exo-tmp-", out _);
        var renamed = false;
        try
        {
            WriteAllToHandle(stagedHandle, bytes);
            if (!FlushFileBuffers(stagedHandle))
                throw new IOException("Could not flush staged file to disk.");
            if (runningBeforeRename is not null && runningBeforeRename())
                throw new GameRunningException();
            AtomicRenameHandle(stagedHandle, root, targetPath, overwrite);
            renamed = true;
        }
        finally
        {
            if (!renamed) TryMarkDeleteOnClose(stagedHandle);
        }
    }

    private static void SafeWriteTextAtomic(string root, string targetPath, string text) =>
        SafeWriteBytesAtomic(root, targetPath, Encoding.UTF8.GetBytes(text), overwrite: true);

    private static void SafeDeleteInGame(string root, string path)
    {
        try
        {
            if (!File.Exists(path) && !Directory.Exists(path)) return;
            if (!IsSafeGamePath(root, path)) return;
            DeletionGate.DeleteFile(path);
        }
        catch { }
    }

    private static void WriteAllToHandle(SafeFileHandle handle, ReadOnlySpan<byte> data)
    {
        var offset = 0;
        while (offset < data.Length)
        {
            if (!WriteFile(handle, ref MemoryMarshal.GetReference(data[offset..]), (uint)(data.Length - offset), out var written, IntPtr.Zero) || written == 0)
            {
                var err = Marshal.GetLastWin32Error();
                throw new IOException($"Could not write staged file (error {err}).");
            }
            offset += (int)written;
        }
    }

    private static bool VerifyFileShaUnderRoot(string root, string path, string expectedSha256)
    {
        if (!IsSafeGamePath(root, path)) return false;
        try
        {
            var finalRoot = FinalPath.Of(root);
            if (finalRoot is null) return false;
            using var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read);
            var finalPath = FinalPath.Of(stream.SafeFileHandle);
            if (finalPath is null || !IsUnderRoot(finalRoot, finalPath)) return false;
            var sha = StreamSha256(stream);
            return sha is not null && sha.Equals(expectedSha256, StringComparison.OrdinalIgnoreCase);
        }
        catch
        {
            return false;
        }
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct FileDispositionInfo
    {
        public byte DeleteFile;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct FileBasicInfo
    {
        public long CreationTime;
        public long LastAccessTime;
        public long LastWriteTime;
        public long ChangeTime;
        public uint FileAttributes;
    }

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern SafeFileHandle CreateFileW(
        string lpFileName,
        uint dwDesiredAccess,
        uint dwShareMode,
        nint lpSecurityAttributes,
        uint dwCreationDisposition,
        uint dwFlagsAndAttributes,
        nint hTemplateFile);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool WriteFile(
        SafeFileHandle hFile,
        ref byte lpBuffer,
        uint nNumberOfBytesToWrite,
        out uint lpNumberOfBytesWritten,
        IntPtr lpOverlapped);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool FlushFileBuffers(SafeFileHandle hFile);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool SetFileInformationByHandle(
        SafeFileHandle hFile,
        uint fileInformationClass,
        IntPtr lpFileInformation,
        uint dwBufferSize);

    [DllImport("kernel32.dll", SetLastError = true)]
    private static extern bool GetFileInformationByHandleEx(
        SafeFileHandle hFile,
        uint fileInformationClass,
        IntPtr lpFileInformation,
        uint dwBufferSize);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern bool GetVolumePathNameW(
        string lpszFileName,
        [Out] char[] lpszVolumePathName,
        uint cchBufferLength);

    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    private static extern bool GetVolumeInformationW(
        string lpRootPathName,
        [Out] char[]? lpVolumeNameBuffer,
        uint nVolumeNameSize,
        IntPtr lpVolumeSerialNumber,
        IntPtr lpMaximumComponentLength,
        out uint lpFileSystemFlags,
        [Out] char[]? lpFileSystemNameBuffer,
        uint nFileSystemNameSize);
}