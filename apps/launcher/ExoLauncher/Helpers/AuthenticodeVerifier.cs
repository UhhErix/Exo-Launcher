using System.Runtime.InteropServices;
using System.Security.Cryptography.X509Certificates;
using Microsoft.Win32.SafeHandles;

namespace ExoLauncher.Helpers;

/// <summary>
/// Validates the embedded signature and exact publisher using Windows trust policy, binding the verified leaf signer
/// certificate directly to WinVerifyTrust's state data over an open handle.
/// </summary>
internal static class AuthenticodeVerifier
{
    private static readonly Guid WinTrustActionGenericVerifyV2 = new("00AAC56B-CD44-11d0-8CC2-00C04FC295EE");
    private static readonly uint[] RevocationUnknown = [0x800B010E, 0x80092012, 0x80092013];
    private const uint WtdUiNone = 2;
    private const uint WtdRevokeNone = 0;
    private const uint WtdRevokeWholeChain = 1;
    private const uint WtdChoiceFile = 1;
    private const uint WtdStateActionVerify = 1;
    private const uint WtdStateActionClose = 2;
    private const uint WtdRevocationCheckChainExcludeRoot = 0x80;
    private const uint WtdCacheOnlyUrlRetrieval = 0x1000;
    private const uint WtdDisableMd2Md4 = 0x2000;
    private const uint SgnrTypeTimestamp = 0x10;

    internal sealed class VerifiedSignature(X509Certificate2 signer, bool revocationVerified) : IDisposable
    {
        public X509Certificate2 Signer { get; } = signer;
        public bool RevocationVerified { get; } = revocationVerified;
        public void Dispose() => Signer.Dispose();
    }

    internal static bool HasPublisher(string path, params string[] expectedPublishers)
    {
        using var verified = VerifyFile(path, revocation: true, allowOfflineFallback: true);
        if (verified is null) return false;
        var publisher = verified.Signer.GetNameInfo(X509NameType.SimpleName, forIssuer: false);
        return expectedPublishers.Contains(publisher, StringComparer.OrdinalIgnoreCase);
    }

    internal static string? Publisher(string path)
    {
        using var verified = VerifyFile(path, revocation: false, allowOfflineFallback: false);
        return verified?.Signer.GetNameInfo(X509NameType.SimpleName, forIssuer: false);
    }

    internal static bool IsMicrosoft(string path)
    {
        using var verified = VerifyFile(path, revocation: true, allowOfflineFallback: true);
        if (verified is null) return false;
        var publisher = verified.Signer.GetNameInfo(X509NameType.SimpleName, forIssuer: false);
        if (!string.Equals(publisher, "Microsoft Corporation", StringComparison.OrdinalIgnoreCase) &&
            !string.Equals(publisher, ".NET", StringComparison.OrdinalIgnoreCase))
            return false;
        return HasOrganization(verified.Signer, "Microsoft Corporation");
    }

    internal static bool HasOrganization(X509Certificate2 certificate, params string[] expectedOrganizations) =>
        certificate.SubjectName.EnumerateRelativeDistinguishedNames()
            .Any(name => !name.HasMultipleElements &&
                         name.GetSingleElementType().Value == "2.5.4.10" &&
                         expectedOrganizations.Contains(name.GetSingleElementValue() ?? string.Empty, StringComparer.Ordinal));

    internal static bool RevocationChecked(string path)
    {
        using var verified = VerifyFile(path, revocation: true, allowOfflineFallback: false);
        return verified is not null;
    }

    internal static bool WinTrustValid(string path)
    {
        using var verified = VerifyFile(path, revocation: true, allowOfflineFallback: true);
        return verified is not null;
    }

    internal static VerifiedSignature? VerifyFile(string path, bool revocation, bool allowOfflineFallback)
    {
        if (!OperatingSystem.IsWindows() || string.IsNullOrWhiteSpace(path)) return null;
        try
        {
            using var stream = new FileStream(path, FileMode.Open, FileAccess.Read, FileShare.Read);
            return VerifyHandle(stream.SafeFileHandle, path, revocation, allowOfflineFallback);
        }
        catch
        {
            return null;
        }
    }

    internal static VerifiedSignature? VerifyHandle(SafeFileHandle fileHandle, string filePath, bool revocation, bool allowOfflineFallback)
    {
        if (!OperatingSystem.IsWindows() || fileHandle.IsInvalid || fileHandle.IsClosed || string.IsNullOrWhiteSpace(filePath))
            return null;

        if (!revocation)
        {
            var (status, cert) = VerifyOnce(fileHandle, filePath, revocation: false);
            return status == 0 && cert is not null ? new VerifiedSignature(cert, revocationVerified: false) : null;
        }

        var (onlineStatus, onlineCert) = VerifyOnce(fileHandle, filePath, revocation: true);
        if (onlineStatus == 0 && onlineCert is not null)
            return new VerifiedSignature(onlineCert, revocationVerified: true);

        onlineCert?.Dispose();
        if (!allowOfflineFallback || !RevocationUnknown.Contains(onlineStatus))
            return null;

        AppLog.Warn($"Signature: revocation could not be checked for {Path.GetFileName(filePath)} (0x{onlineStatus:X8}); falling back to signature check.");
        var (offlineStatus, offlineCert) = VerifyOnce(fileHandle, filePath, revocation: false);
        if (offlineStatus == 0 && offlineCert is not null)
            return new VerifiedSignature(offlineCert, revocationVerified: false);

        offlineCert?.Dispose();
        return null;
    }

    private static (uint Status, X509Certificate2? Signer) VerifyOnce(SafeFileHandle fileHandle, string filePath, bool revocation)
    {
        var pathPointer = IntPtr.Zero;
        var filePointer = IntPtr.Zero;
        var addedRef = false;
        var action = WinTrustActionGenericVerifyV2;
        var data = new WinTrustData
        {
            Size = (uint)Marshal.SizeOf<WinTrustData>(),
            UiChoice = WtdUiNone,
            RevocationChecks = revocation ? WtdRevokeWholeChain : WtdRevokeNone,
            UnionChoice = WtdChoiceFile,
            StateAction = WtdStateActionVerify,
            ProviderFlags = (revocation ? WtdRevocationCheckChainExcludeRoot : WtdCacheOnlyUrlRetrieval) | WtdDisableMd2Md4,
        };
        var stateOpened = false;
        try
        {
            fileHandle.DangerousAddRef(ref addedRef);
            pathPointer = Marshal.StringToCoTaskMemUni(filePath);
            var file = new WinTrustFileInfo
            {
                Size = (uint)Marshal.SizeOf<WinTrustFileInfo>(),
                FilePath = pathPointer,
                FileHandle = fileHandle.DangerousGetHandle(),
            };
            filePointer = Marshal.AllocCoTaskMem(Marshal.SizeOf<WinTrustFileInfo>());
            Marshal.StructureToPtr(file, filePointer, false);
            data.FileInfo = filePointer;

            var status = WinVerifyTrust(new IntPtr(-1), ref action, ref data);
            stateOpened = data.StateData != IntPtr.Zero;
            if (status != 0 || !stateOpened)
                return (status, null);

            var cert = ExtractVerifiedLeafSigner(data.StateData);
            return cert is not null ? (0u, cert) : (uint.MaxValue, null);
        }
        catch
        {
            return (uint.MaxValue, null);
        }
        finally
        {
            if (stateOpened)
            {
                data.StateAction = WtdStateActionClose;
                try { _ = WinVerifyTrust(new IntPtr(-1), ref action, ref data); }
                catch { }
            }
            if (filePointer != IntPtr.Zero) Marshal.FreeCoTaskMem(filePointer);
            if (pathPointer != IntPtr.Zero) Marshal.FreeCoTaskMem(pathPointer);
            if (addedRef) fileHandle.DangerousRelease();
        }
    }

    private static X509Certificate2? ExtractVerifiedLeafSigner(IntPtr stateData)
    {
        var provData = WTHelperProvDataFromStateData(stateData);
        if (provData == IntPtr.Zero) return null;

        var provSignerPtr = WTHelperGetProvSignerFromChain(provData, 0, counterSigner: false, 0);
        if (provSignerPtr == IntPtr.Zero) return null;

        var signer = Marshal.PtrToStructure<CryptProviderSgnr>(provSignerPtr);
        if (signer.DwError != 0 || signer.CsCertChain == 0) return null;

        var provCertPtr = WTHelperGetProvCertFromChain(provSignerPtr, 0);
        if (provCertPtr == IntPtr.Zero) return null;

        var certInfo = Marshal.PtrToStructure<CryptProviderCert>(provCertPtr);
        if (certInfo.PCert == IntPtr.Zero || certInfo.DwError != 0 || certInfo.FTestCert != 0 || certInfo.DwRevokedReason != 0)
            return null;

        var cert = new X509Certificate2(certInfo.PCert);
        if (DateTime.UtcNow > cert.NotAfter.ToUniversalTime() && !HasValidTimestampCountersigner(provData, signer, cert))
        {
            cert.Dispose();
            return null;
        }
        return cert;
    }

    private static bool HasValidTimestampCountersigner(IntPtr provData, CryptProviderSgnr signer, X509Certificate2 leaf)
    {
        if (signer.CsCounterSigners == 0) return false;
        var verifyAt = FileTimeToUtc(signer.SftVerifyAsOfLow, signer.SftVerifyAsOfHigh);
        if (verifyAt is null || verifyAt.Value < leaf.NotBefore.ToUniversalTime() || verifyAt.Value > leaf.NotAfter.ToUniversalTime())
            return false;

        for (uint i = 0; i < signer.CsCounterSigners; i++)
        {
            var csPtr = WTHelperGetProvSignerFromChain(provData, 0, counterSigner: true, i);
            if (csPtr == IntPtr.Zero) continue;
            var cs = Marshal.PtrToStructure<CryptProviderSgnr>(csPtr);
            if ((cs.DwSignerType & SgnrTypeTimestamp) != 0 && cs.DwError == 0)
                return true;
        }
        return false;
    }

    private static DateTime? FileTimeToUtc(uint low, uint high)
    {
        var ft = ((long)high << 32) | low;
        if (ft <= 0) return null;
        try { return DateTime.FromFileTimeUtc(ft); }
        catch { return null; }
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct WinTrustFileInfo
    {
        public uint Size;
        public IntPtr FilePath;
        public IntPtr FileHandle;
        public IntPtr KnownSubject;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct WinTrustData
    {
        public uint Size;
        public IntPtr PolicyCallbackData;
        public IntPtr SipClientData;
        public uint UiChoice;
        public uint RevocationChecks;
        public uint UnionChoice;
        public IntPtr FileInfo;
        public uint StateAction;
        public IntPtr StateData;
        public IntPtr UrlReference;
        public uint ProviderFlags;
        public uint UiContext;
        public IntPtr SignatureSettings;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct CryptProviderSgnr
    {
        public uint CbStruct;
        public uint SftVerifyAsOfLow;
        public uint SftVerifyAsOfHigh;
        public uint CsCertChain;
        public IntPtr PasCertChain;
        public uint DwSignerType;
        public IntPtr PsSigner;
        public uint DwError;
        public uint CsCounterSigners;
        public IntPtr PasCounterSigners;
        public IntPtr PChainContext;
    }

    [StructLayout(LayoutKind.Sequential)]
    private struct CryptProviderCert
    {
        public uint CbStruct;
        public IntPtr PCert;
        public int FCommercial;
        public int FTrustedRoot;
        public int FSelfSigned;
        public int FTestCert;
        public uint DwRevokedReason;
        public uint DwConfidence;
        public uint DwError;
    }

    [DllImport("wintrust.dll", ExactSpelling = true, SetLastError = true)]
    private static extern uint WinVerifyTrust(IntPtr window, ref Guid actionId, ref WinTrustData trustData);

    [DllImport("wintrust.dll", ExactSpelling = true)]
    private static extern IntPtr WTHelperProvDataFromStateData(IntPtr stateData);

    [DllImport("wintrust.dll", ExactSpelling = true)]
    private static extern IntPtr WTHelperGetProvSignerFromChain(
        IntPtr provData,
        uint idxSigner,
        [MarshalAs(UnmanagedType.Bool)] bool counterSigner,
        uint idxCounterSigner);

    [DllImport("wintrust.dll", ExactSpelling = true)]
    private static extern IntPtr WTHelperGetProvCertFromChain(IntPtr provSigner, uint idxCert);
}