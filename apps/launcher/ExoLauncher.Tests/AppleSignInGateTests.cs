using ExoLauncher.Services;

namespace ExoLauncher.Tests;

[Collection(AppleMusicTokenState.Name)]
public sealed class AppleSignInGateTests
{
    [Theory]
    [InlineData("https://authorize.music.apple.com/woa?a=token&referrer=https%3A%2F%2Fmusic.exo.local%2F")]
    [InlineData("https://authorize.music.apple.com/")]
    [InlineData("https://idmsa.apple.com/appleauth/auth/authorize/signin")]
    [InlineData("https://appleid.apple.com/")]
    [InlineData("https://id.apple.com/")]
    [InlineData("https://account.apple.com/")]
    [InlineData("https://gsa.apple.com/")]
    [InlineData("https://setup.icloud.com/")]
    [InlineData("https://www.icloud.com/")]
    [InlineData("about:blank")]
    public void AuthorisationPopupTargetsAreHostedInside(string uri) =>
        Assert.True(MusicWebPolicy.IsAppleAuthorisationPopupTarget(uri));

    [Theory]
    [InlineData("https://music.apple.com/search")]
    [InlineData("https://music.exo.local/index.html")]
    [InlineData("https://support.apple.com/")]
    [InlineData("https://accounts.google.com/")]
    [InlineData("https://authorize.music.apple.com.evil.example/")]
    [InlineData("https://evilapple.com/")]
    [InlineData("https://apple.com.evil.example/")]
    [InlineData("http://authorize.music.apple.com/")]
    [InlineData("https://user@authorize.music.apple.com/")]
    [InlineData("https://authorize.music.apple.com:8443/")]
    [InlineData("javascript:alert(1)")]
    [InlineData("")]
    public void OtherPopupTargetsAreRefused(string? uri) =>
        Assert.False(MusicWebPolicy.IsAppleAuthorisationPopupTarget(uri));

    [Fact]
    public void NullPopupTargetIsRefused() =>
        Assert.False(MusicWebPolicy.IsAppleAuthorisationPopupTarget(null));

    [Theory]
    [InlineData("https://authorize.music.apple.com/woa")]
    [InlineData("https://idmsa.apple.com/appleauth/auth/signin")]
    public void AuthorisationDocumentsAreStrictHttps(string uri) =>
        Assert.True(MusicWebPolicy.IsAppleAuthorisationDocument(uri));

    [Theory]
    [InlineData("about:blank")]
    [InlineData("https://music.apple.com/")]
    [InlineData("http://idmsa.apple.com/")]
    public void NonAuthorisationDocumentsAreNotAuthorisationDocuments(string uri) =>
        Assert.False(MusicWebPolicy.IsAppleAuthorisationDocument(uri));

    [Fact]
    public void SecondBeginIsRefusedWhileSignInIsInFlight()
    {
        var gate = new AppleSignInGate();
        Assert.False(gate.InFlight);
        Assert.True(gate.TryBegin());
        Assert.True(gate.InFlight);
        Assert.False(gate.TryBegin());
        Assert.True(gate.InFlight);
        gate.Release();
        Assert.False(gate.InFlight);
        Assert.True(gate.TryBegin());
        gate.Release();
    }

    [Fact]
    public async Task ClosingTheWindowCancelsTheWaitPromptly()
    {
        var gate = new AppleSignInGate();
        Assert.True(gate.TryBegin());
        var cancelled = gate.CancelledTask;
        Assert.NotNull(cancelled);
        Assert.False(cancelled!.IsCompleted);
        gate.Cancel();
        await cancelled.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);
        Assert.True(cancelled.IsCompleted);
        gate.Release();
    }

    [Fact]
    public void CancelAfterReleaseDoesNotCancelTheNextSignIn()
    {
        var gate = new AppleSignInGate();
        Assert.True(gate.TryBegin());
        gate.Release();
        gate.Cancel();
        Assert.True(gate.TryBegin());
        var cancelled = gate.CancelledTask;
        Assert.NotNull(cancelled);
        Assert.False(cancelled!.IsCompleted);
        gate.Release();
    }

    [Fact]
    public void CancelWithoutSignInIsANoOp()
    {
        var gate = new AppleSignInGate();
        gate.Cancel();
        Assert.False(gate.InFlight);
        Assert.Null(gate.CancelledTask);
    }

    [Fact]
    public void NoWindowIsFocusedOrClosedWhenNoneIsOpen()
    {
        var gate = new AppleSignInGate();
        Assert.False(gate.HasOpenWindow);
        gate.FocusWindow();
        gate.CloseWindow();
        gate.AttachWindow(null);
        Assert.False(gate.HasOpenWindow);
        Assert.False(gate.OwnsWindow(null));
    }

    [Fact]
    public void AttachWithoutSignInDoesNotStick()
    {
        var gate = new AppleSignInGate();
        gate.AttachWindow(null);
        Assert.True(gate.TryBegin());
        Assert.False(gate.HasOpenWindow);
        gate.Release();
        Assert.False(gate.HasOpenWindow);
    }

    [Fact]
    public void PopupCentersOverOwnerAndClampsToWorkArea()
    {
        var (x, y, w, h) = MusicWebHostWindow.ComputePopupRect(
            ownerRect: (100, 80, 1300, 880),
            workArea: (0, 0, 1920, 1040),
            size: (540, 720));
        Assert.Equal(540, w);
        Assert.Equal(720, h);
        Assert.Equal(100 + (1200 - 540) / 2, x);
        Assert.Equal(80 + (800 - 720) / 2, y);

        var (cx, cy, _, _) = MusicWebHostWindow.ComputePopupRect(
            ownerRect: (1600, 600, 2200, 1200),
            workArea: (0, 0, 1920, 1040),
            size: (540, 720));
        Assert.Equal(1920 - 540, cx);
        Assert.Equal(1040 - 720, cy);
    }

    [Fact]
    public void PopupFollowsOwnerMoveByExactDeltaAndClamps()
    {
        var (nx, ny) = MusicWebHostWindow.ComputeFollowedPosition(
            previousOwner: (100, 100, 1300, 900),
            currentOwner: (260, 175, 1460, 975),
            currentPopup: (430, 140, 970, 860),
            workArea: (0, 0, 1920, 1040));
        Assert.Equal(590, nx);
        Assert.Equal(215, ny);

        var (clampedX, clampedY) = MusicWebHostWindow.ComputeFollowedPosition(
            previousOwner: (100, 100, 1300, 900),
            currentOwner: (1700, 600, 2900, 1400),
            currentPopup: (430, 140, 970, 860),
            workArea: (0, 0, 1920, 1040));
        Assert.Equal(1920 - 540, clampedX);
        Assert.Equal(1040 - 720, clampedY);
    }

    [Fact]
    public async Task PopupWindowIsOwnedModalAndNotShownUntilAsked()
    {
        var owner = MusicWebHostWindow.CreateHidden(1000, 700);
        MusicWebHostWindow? popup = null;
        try
        {
            var gate = new AppleSignInGate();
            Assert.True(gate.TryBegin());
            var opened = gate.WindowOpenedTask;
            Assert.NotNull(opened);
            Assert.False(opened!.IsCompleted);

            popup = MusicWebHostWindow.CreatePopup("Apple Music · Exo", (540, 720), owner.Handle, modal: true);
            Assert.Equal(owner.Handle, popup.OwnerHandle);
            Assert.True(popup.IsModal);
            Assert.False(Win32Native.IsWindowVisible(popup.Handle));
            Assert.Equal(owner.Handle, GetWindowLongPtrW(popup.Handle, -8));

            gate.AttachWindow(popup);
            await opened.WaitAsync(TimeSpan.FromSeconds(2), TestContext.Current.CancellationToken);
            Assert.True(gate.HasOpenWindow);
            Assert.True(gate.OwnsWindow(popup));
            gate.Release();
        }
        finally
        {
            popup?.Close();
            owner.Close();
        }
    }

    [Fact]
    public void FollowOwnerAndDpiClampPopupSizeToSmallerMonitorWorkArea()
    {
        var (x, y, w, h) = MusicWebHostWindow.ComputeFollowedRect(
            previousOwner: (0, 0, 1200, 800),
            currentOwner: (2000, 100, 2400, 600),
            currentPopup: (330, 40, 870, 760),
            workArea: (1920, 0, 2400, 600));
        Assert.Equal(480, w);
        Assert.Equal(600, h);
        Assert.Equal(1920, x);
        Assert.Equal(0, y);

        var (dx, dy, dw, dh) = MusicWebHostWindow.ClampRectToWorkArea(
            rect: (1850, -50, 2650, 900),
            workArea: (1920, 0, 2560, 720));
        Assert.Equal(640, dw);
        Assert.Equal(720, dh);
        Assert.Equal(1920, dx);
        Assert.Equal(0, dy);
    }

    [Fact]
    public void OffThreadCloseAndGateDispatchMarshalToUiThread()
    {
        var queued = new System.Collections.Concurrent.ConcurrentQueue<Action>();
        var gate = new AppleSignInGate(action => queued.Enqueue(action));
        var owner = MusicWebHostWindow.CreateHidden(800, 600);
        MusicWebHostWindow? popup = null;
        try
        {
            Assert.True(gate.TryBegin());
            var closedOnThread = 0;
            var creatingThread = Environment.CurrentManagedThreadId;
            popup = MusicWebHostWindow.CreatePopup("Apple Music · Exo", (540, 720), owner.Handle, modal: true, postUi: action => queued.Enqueue(action));
            popup.Closed += () => closedOnThread = Environment.CurrentManagedThreadId;
            gate.AttachWindow(popup);

            var done = new ManualResetEventSlim(false);
            var worker = new Thread(() => { try { gate.CloseWindow(); } finally { done.Set(); } }) { IsBackground = true };
            worker.Start();
            Assert.True(done.Wait(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken));
            Assert.False(popup.IsClosed);
            Assert.NotEmpty(queued);

            while (queued.TryDequeue(out var work)) work();
            Assert.True(popup.IsClosed);
            Assert.Equal(creatingThread, closedOnThread);
            gate.Release();
        }
        finally
        {
            popup?.Close();
            owner.Close();
        }
    }

    [Fact]
    public async Task SignInPostCloseGraceAndUserTokenFallbackPreventFalseCancels()
    {
        var validToken = "music_user_token_valid_1234567890_abcdef";
        var tokenEl = System.Text.Json.JsonDocument.Parse("\"" + validToken + "\"").RootElement.Clone();

        var gate1 = new AppleSignInGate();
        Assert.True(gate1.TryBegin());
        var auth1 = new TaskCompletionSource<System.Text.Json.JsonElement?>(TaskCreationOptions.RunContinuationsAsynchronously);
        var cancelCalls1 = 0;
        var task1 = MusicEngineService.ResolveAppleSignInAsync(
            gate1, auth1.Task,
            readUserToken: () => Task.FromResult<System.Text.Json.JsonElement?>(null),
            cancelAuthorize: () => { cancelCalls1++; return Task.CompletedTask; },
            postCloseGrace: TimeSpan.FromMilliseconds(400));
        gate1.Cancel();
        await Task.Delay(50, TestContext.Current.CancellationToken);
        auth1.SetResult(tokenEl);
        var res1 = await task1;
        Assert.False(res1.Cancelled);
        Assert.Equal(validToken, res1.UserToken);
        Assert.Equal(0, cancelCalls1);
        gate1.Release();

        var gate2 = new AppleSignInGate();
        Assert.True(gate2.TryBegin());
        var auth2 = new TaskCompletionSource<System.Text.Json.JsonElement?>(TaskCreationOptions.RunContinuationsAsynchronously);
        var cancelCalls2 = 0;
        var task2 = MusicEngineService.ResolveAppleSignInAsync(
            gate2, auth2.Task,
            readUserToken: () => Task.FromResult<System.Text.Json.JsonElement?>(tokenEl),
            cancelAuthorize: () => { cancelCalls2++; return Task.CompletedTask; },
            postCloseGrace: TimeSpan.FromMilliseconds(30));
        gate2.Cancel();
        var settled2 = await task2;
        Assert.False(settled2.Cancelled);
        Assert.Equal(validToken, settled2.UserToken);
        Assert.Equal(0, cancelCalls2);
        gate2.Release();

        var gate3 = new AppleSignInGate();
        Assert.True(gate3.TryBegin());
        var auth3 = new TaskCompletionSource<System.Text.Json.JsonElement?>(TaskCreationOptions.RunContinuationsAsynchronously);
        var cancelCalls3 = 0;
        var task3 = MusicEngineService.ResolveAppleSignInAsync(
            gate3, auth3.Task,
            readUserToken: () => Task.FromResult<System.Text.Json.JsonElement?>(System.Text.Json.JsonDocument.Parse("\"\"").RootElement.Clone()),
            cancelAuthorize: () => { cancelCalls3++; return Task.CompletedTask; },
            postCloseGrace: TimeSpan.FromMilliseconds(30));
        gate3.Cancel();
        var res3 = await task3;
        Assert.True(res3.Cancelled);
        Assert.Null(res3.UserToken);
        Assert.Equal(1, cancelCalls3);
        gate3.Release();

        var gate4 = new AppleSignInGate();
        Assert.True(gate4.TryBegin());
        var auth4 = new TaskCompletionSource<System.Text.Json.JsonElement?>(TaskCreationOptions.RunContinuationsAsynchronously);
        var cancelCalls4 = 0;
        var task4 = MusicEngineService.ResolveAppleSignInAsync(
            gate4, auth4.Task,
            readUserToken: () => Task.FromResult<System.Text.Json.JsonElement?>(null),
            cancelAuthorize: () => { cancelCalls4++; return Task.CompletedTask; },
            postCloseGrace: TimeSpan.FromMilliseconds(400));
        gate4.Cancel();
        await Task.Delay(30, TestContext.Current.CancellationToken);
        auth4.SetResult(null);
        var res4 = await task4;
        Assert.True(res4.Cancelled);
        Assert.Null(res4.UserToken);
        Assert.Equal(0, cancelCalls4);
        gate4.Release();
    }

    [Fact]
    public async Task SignInOpenTimeoutCancelsInsteadOfReturningFalseOkAndWedgingGate()
    {
        var gate = new AppleSignInGate();
        Assert.True(gate.TryBegin());
        var authCall = new TaskCompletionSource<System.Text.Json.JsonElement?>(TaskCreationOptions.RunContinuationsAsynchronously);
        var cancelCalls = 0;
        var completion = Task.Run(async () =>
        {
            try
            {
                var r = await MusicEngineService.ResolveAppleSignInAsync(
                    gate, authCall.Task,
                    () => Task.FromResult<System.Text.Json.JsonElement?>(null),
                    () => { cancelCalls++; return Task.CompletedTask; },
                    postCloseGrace: TimeSpan.FromSeconds(10));
                if (r.TimedOutOpening) return (false, (string?)"Apple Music did not open its sign-in window. Try again.");
                return (false, (string?)"other");
            }
            finally
            {
                gate.Release();
            }
        });

        var (ok, message) = await MusicEngineService.WaitForAppleSignInOpenAsync(gate, completion, TimeSpan.FromMilliseconds(40));
        Assert.False(ok);
        Assert.Contains("did not open its sign-in window", message);
        Assert.False(gate.InFlight);
        Assert.Equal(1, cancelCalls);
    }

    [Fact]
    public async Task EngineInfoReportsClearFallbackReasonWhenWebEngineIsUsed()
    {
        var prevEngine = Environment.GetEnvironmentVariable(AppleMusicTokenProvider.EngineVariable);
        try
        {
            Environment.SetEnvironmentVariable(AppleMusicTokenProvider.EngineVariable, "web");
            var service = new MusicEngineService();
            Assert.False(await service.AppleNativeLatchedAsync());
            var (engine, notice) = service.AppleEngineInfo();
            Assert.Equal("web", engine);
            Assert.NotNull(notice);
            Assert.Contains("EXO_APPLE_MUSIC_ENGINE=web", notice);
        }
        finally
        {
            Environment.SetEnvironmentVariable(AppleMusicTokenProvider.EngineVariable, prevEngine);
            AppleMusicTokenProvider.ResetForTests();
        }
    }

    [System.Runtime.InteropServices.DllImport("user32.dll", EntryPoint = "GetWindowLongPtrW")]
    private static extern nint GetWindowLongPtrW(nint hwnd, int index);
}
