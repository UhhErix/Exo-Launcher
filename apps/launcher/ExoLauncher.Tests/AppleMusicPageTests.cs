using System.Net;
using System.Reflection;
using System.Text;
using System.Text.Json;
using ExoLauncher.Services;

namespace ExoLauncher.Tests;

[Collection(AppleMusicTokenState.Name)]
public sealed class AppleMusicPageTests
{
    [Fact]
    public async Task LyricLookupRejectsLateRequestsForAnotherSongAndOmitsAccountAndQueueData()
    {
        var result = await RunPageWithFakeMusicKitAsync("""
            window.MusicKit = { configure: async () => ({
              isAuthorized: true, addEventListener() {}, nowPlayingItem: {
                id: "i.abc", type: "librarySong", attributes: {
                  name: "Song", artistName: "Singer", albumName: "Record", durationInMillis: 135000,
                  playParams: {catalogId: "987"}
                }
              }
            })};
            /*RUN*/
            (async () => ({
              old: await window.__exoMK.view("lyricSong", {uri: "am:library-songs:i.old"}),
              same: await window.__exoMK.view("lyricSong", {uri: "am:library-songs:i.abc"})
            }))()
            """);
        Assert.Empty(result.GetProperty("old").EnumerateObject());
        var song = result.GetProperty("same").GetProperty("song");
        Assert.Equal(["album", "artists", "durationMs", "title"], song.EnumerateObject().Select(p => p.Name).Order());
        Assert.Equal("Singer", song.GetProperty("artists")[0].GetString());
        Assert.Equal(135000, song.GetProperty("durationMs").GetInt32());
    }

    [Theory]
    [InlineData("https://music.exo.local/index.html")]
    [InlineData("https://music.apple.com/search")]
    public void OwnedPageIsApplesPlayerDocument(string uri)
    {
        Assert.True(MusicWebPolicy.IsServiceDocument("apple", uri));
        Assert.True(MusicWebPolicy.IsPlayerDocument("apple", uri));
    }

    [Theory]
    [InlineData("https://music.exo.local.evil.example/")]
    [InlineData("https://music.apple.com.evil.example/")]
    [InlineData("https://example.com/")]
    public void LookalikesAreNotApplesPlayerDocument(string uri)
    {
        Assert.False(MusicWebPolicy.IsServiceDocument("apple", uri));
        Assert.False(MusicWebPolicy.IsPlayerDocument("apple", uri));
        Assert.False(MusicWebPolicy.IsPlayerDocument("spotify", uri));
    }

    [Fact]
    public void OwnedPageLoadsOnlyMusicKitAndCarriesNoToken()
    {
        Assert.Contains("https://js-cdn.music.apple.com/musickit/v3/musickit.js", AppleMusicPage.PageHtml);
        Assert.Contains("__exoMK", AppleMusicPage.PageHtml);
        Assert.DoesNotContain("music.apple.com/search", AppleMusicPage.PageHtml);
        Assert.DoesNotContain("eyJ", AppleMusicPage.PageHtml);
    }

    [Fact]
    public void ConfigureHandsTheTokenAsJsonData()
    {
        var expr = AppleMusicPage.Configure("a\"b");
        Assert.Contains("window.__exoMK", expr);
        Assert.Contains("configure(", expr);
        Assert.Contains("a\\u0022b", expr);
    }

    [Fact]
    public void OwnedPageReportsConfiguredAndSignedIn()
    {
        Assert.Contains("status: function () { return { ready: !!instance, signedIn: signedIn(), playing: !!instance && !!instance.isPlaying, hasItem: !!instance && !!instance.nowPlayingItem }; }", AppleMusicPage.PageHtml);
        Assert.Equal("window.__exoMK&&window.__exoMK.status()", AppleMusicPage.Status());
    }

    [Fact]
    public void TokenRotationNeverReloadsOverPlayingMusic()
    {
        var now = DateTimeOffset.UtcNow;
        var expired = now.AddMinutes(-1);
        var valid = now.AddMinutes(5);
        Assert.False(AppleMusicPage.RotationShouldReload(playing: true, hasItem: false, startsPlayback: true, expired, now));
        Assert.False(AppleMusicPage.RotationShouldReload(playing: true, hasItem: true, startsPlayback: true, expired, now));
        Assert.True(AppleMusicPage.RotationShouldReload(playing: false, hasItem: false, startsPlayback: false, valid, now));
        Assert.False(AppleMusicPage.RotationShouldReload(playing: false, hasItem: true, startsPlayback: false, expired, now));
        Assert.False(AppleMusicPage.RotationShouldReload(playing: false, hasItem: true, startsPlayback: true, valid, now));
        Assert.True(AppleMusicPage.RotationShouldReload(playing: false, hasItem: true, startsPlayback: true, expired, now));
        Assert.True(AppleMusicPage.RotationShouldReload(playing: false, hasItem: true, startsPlayback: true, now, now));
    }

    [Fact]
    public void ConfigureRotatesInPlaceOrAsksForAReloadWithoutHalfMutatingMusicKit()
    {
        Assert.Contains("fetchDiag.setToken(token)", AppleMusicPage.PageHtml);
        Assert.Contains("if (fetchDiag.rotates)", AppleMusicPage.PageHtml);
        Assert.Contains("return 'reload'", AppleMusicPage.PageHtml);
        Assert.DoesNotContain("swapToken", AppleMusicPage.PageHtml);
        Assert.DoesNotContain("tokenSwapped", AppleMusicPage.PageHtml);
    }

    [Fact]
    public void AuthorizeSignsOutFirstWhenThePageStillHoldsASession()
    {
        Assert.Contains("if (!m.isAuthorized) return m.authorize();", AppleMusicPage.PageHtml);
        Assert.Contains("m.unauthorize()", AppleMusicPage.PageHtml);
    }

    [Fact]
    public void PageUserTokenAsksTheInstanceForItsToken()
    {
        Assert.Equal("window.__exoMK&&window.__exoMK.userToken()", AppleMusicPage.UserToken());
        Assert.Contains("instance.musicUserToken", AppleMusicPage.PageHtml);
    }

    private sealed class TokenEndpointHandler : HttpMessageHandler
    {
        internal int Calls;
        internal required Func<int, HttpResponseMessage> Respond;

        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken)
        {
            Interlocked.Increment(ref Calls);
            return Task.FromResult(Respond(Calls));
        }
    }

    private static HttpResponseMessage TokenReply(HttpStatusCode status = HttpStatusCode.OK)
    {
        var expires = DateTimeOffset.UtcNow.AddMinutes(10).ToString("o", System.Globalization.CultureInfo.InvariantCulture);
        return new HttpResponseMessage(status)
        {
            Content = new StringContent("{\"ok\":true,\"token\":\"a.b.c\",\"expiresAt\":\"" + expires + "\"}", Encoding.UTF8, "application/json"),
        };
    }

    private static (string? Key, string? Engine) ClearAppleEnv()
    {
        var key = Environment.GetEnvironmentVariable(AppleMusicTokenProvider.KeyFileVariable);
        var engine = Environment.GetEnvironmentVariable(AppleMusicTokenProvider.EngineVariable);
        Environment.SetEnvironmentVariable(AppleMusicTokenProvider.KeyFileVariable, null);
        Environment.SetEnvironmentVariable(AppleMusicTokenProvider.EngineVariable, null);
        return (key, engine);
    }

    private static void RestoreAppleEnv((string? Key, string? Engine) saved)
    {
        Environment.SetEnvironmentVariable(AppleMusicTokenProvider.KeyFileVariable, saved.Key);
        Environment.SetEnvironmentVariable(AppleMusicTokenProvider.EngineVariable, saved.Engine);
        AppleMusicTokenProvider.ResetForTests();
    }

    private static void SetPrivateField(object target, string name, object? value) =>
        target.GetType().GetField(name, BindingFlags.NonPublic | BindingFlags.Instance)!.SetValue(target, value);

    [Fact]
    public async Task EngineLatchRetriesAfterATransientTokenOutageBeforeACoreExists()
    {
        var saved = ClearAppleEnv();
        var failing = new TokenEndpointHandler { Respond = _ => new HttpResponseMessage(HttpStatusCode.InternalServerError) };
        var working = new TokenEndpointHandler { Respond = _ => TokenReply() };
        try
        {
            using var failHttp = ExoHttp.Create(TimeSpan.FromSeconds(5), failing);
            AppleMusicTokenProvider.SetHttpForTests(failHttp);
            var service = new MusicEngineService();
            Assert.False(await service.AppleNativeLatchedAsync());
            using var okHttp = ExoHttp.Create(TimeSpan.FromSeconds(5), working);
            AppleMusicTokenProvider.SetHttpForTests(okHttp);
            Assert.True(await service.AppleNativeLatchedAsync());
            Assert.True(await service.AppleNativeLatchedAsync());
            Assert.Equal(1, working.Calls);
        }
        finally { RestoreAppleEnv(saved); }
    }

    [Fact]
    public async Task StatusPollAsksForConfigureWhenThePageTokenIsMissing()
    {
        var saved = ClearAppleEnv();
        var handler = new TokenEndpointHandler { Respond = _ => TokenReply() };
        try
        {
            using var http = ExoHttp.Create(TimeSpan.FromSeconds(5), handler);
            AppleMusicTokenProvider.SetHttpForTests(http);
            var service = new MusicEngineService();
            SetPrivateField(service, "_appleNativePage", true);
            SetPrivateField(service, "_appleEngineLatched", true);
            SetPrivateField(service, "_musicWebService", "apple");
            var method = typeof(MusicEngineService).GetMethod("AppleNativeStatusAsync", BindingFlags.NonPublic | BindingFlags.Instance)!;
            var reply = await (Task<JsonElement?>)method.Invoke(service, null)!;
            Assert.NotNull(reply);
            Assert.False(reply!.Value.GetProperty("ready").GetBoolean());
            Assert.Equal(1, handler.Calls);
        }
        finally { RestoreAppleEnv(saved); }
    }

    [Fact]
    public async Task PageTokenCheckStartedFromInsideAnotherCheckIsDroppedNotNested()
    {
        var service = new MusicEngineService();
        var runs = 0;
        var nestedReturned = false;
        var release = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        var firstStarted = new TaskCompletionSource(TaskCreationOptions.RunContinuationsAsynchronously);
        service.ApplePageTokenCheckForTests = async () =>
        {
            if (Interlocked.Increment(ref runs) > 1) return;
            service.StartApplePageTokenCheck();
            nestedReturned = true;
            firstStarted.TrySetResult();
            await release.Task;
        };

        service.StartApplePageTokenCheck();
        await firstStarted.Task.WaitAsync(TimeSpan.FromSeconds(5), TestContext.Current.CancellationToken);
        await Task.Delay(100, TestContext.Current.CancellationToken);
        Assert.True(nestedReturned);
        Assert.Equal(1, Volatile.Read(ref runs));

        release.TrySetResult();
        var deadline = DateTime.UtcNow.AddSeconds(5);
        while (Volatile.Read(ref runs) < 2 && DateTime.UtcNow < deadline)
        {
            service.StartApplePageTokenCheck();
            await Task.Delay(20, TestContext.Current.CancellationToken);
        }
        Assert.Equal(2, Volatile.Read(ref runs));
    }

    [Fact]
    public void AuthorizeIsSingleFlightAndCancellable()
    {
        Assert.Contains("if (authorizing) return authorizing;", AppleMusicPage.PageHtml);
        Assert.Contains("function cancelAuthorize() { authorizing = null; return true; }", AppleMusicPage.PageHtml);
        Assert.Equal("window.__exoMK&&window.__exoMK.authorize()", AppleMusicPage.Authorize());
        Assert.Equal("window.__exoMK&&window.__exoMK.cancelAuthorize()", AppleMusicPage.CancelAuthorize());
    }

    [Fact]
    public void PlaySongsCarriesIdsAsJson()
    {
        var expr = AppleMusicPage.PlaySongs(["111", "222"], 1);
        Assert.Contains("[\"111\",\"222\"]", expr);
        Assert.Contains(",1)", expr);
    }

    [Fact]
    public async Task LyricsResolveLibrarySongVariantsAndKeepProviderFailuresPrivate()
    {
        var result = await RunPageWithFakeMusicKitAsync("""
            const now = {id: "i.test", type: "librarySong", playParams: {},
              attributes: {playParams: {catalogId: "1122"}}};
            const paths = [];
            window.MusicKit = {
              configure: async () => ({
                isAuthorized: true, nowPlayingItem: now, addEventListener() {},
                api: {music: async path => {
                  paths.push(path);
                  if (path.includes("/me/")) return {status: 200, data: [{attributes:{}}]};
                  if (path.endsWith("/syllable-lyrics")) return {data: {errors:[{status: "404"}]}};
                  throw {response: {status: 503}, message: "sensitive failure details"};
                }}
              })
            };
            /*RUN*/
            (async () => {
              const player = await window.__exoMK.view("player", {});
              const failed = await window.__exoMK.view("lyrics", {uri: player.trackUri});
              const missing = await window.__exoMK.view("lyrics", {uri:"am:library-songs:i.other"});
              return {paths, failed, missing};
            })()
            """);
        var paths = result.GetProperty("paths").EnumerateArray().Select(p => p.GetString()).ToArray();
        Assert.Equal(["/v1/catalog/us/songs/1122/syllable-lyrics", "/v1/catalog/us/songs/1122/lyrics",
            "/v1/me/library/songs/i.other"], paths);
        var failed = result.GetProperty("failed");
        Assert.Equal("request", failed.GetProperty("reason").GetString());
        Assert.Equal(503, failed.GetProperty("httpStatus").GetInt32());
        Assert.DoesNotContain("sensitive", failed.GetRawText());
        Assert.Equal("no-catalog", result.GetProperty("missing").GetProperty("reason").GetString());
    }

    [Fact]
    public async Task EmptySyllableResponseFallsBackToTheSameSongsTimedLyrics()
    {
        var result = await RunPageWithFakeMusicKitAsync("""
            const paths = [];
            globalThis.DOMParser = class {
              parseFromString(xml) {
                return { getElementsByTagName: () => xml === "line"
                  ? [{textContent:"Hello", getAttribute: k => k === "begin" ? "1250ms" : ""}]
                  : [] };
              }
            };
            window.MusicKit = {
              configure: async () => ({
                isAuthorized: true,
                addEventListener() {},
                api: { music: async path => {
                  paths.push(path);
                  const ttml = path.endsWith("/syllable-lyrics") ? "empty" : "line";
                  return {data: {data: [{attributes:{ttml}}]}};
                }}
              })
            };
            /*RUN*/
            window.__exoMK.view("lyrics", {uri:"am:songs:123"}).then(r => ({...r, paths}))
            """);
        var paths = result.GetProperty("paths");
        Assert.Equal(2, paths.GetArrayLength());
        Assert.Equal("/v1/catalog/us/songs/123/syllable-lyrics", paths[0].GetString());
        Assert.Equal("/v1/catalog/us/songs/123/lyrics", paths[1].GetString());
        Assert.True(result.GetProperty("synced").GetBoolean());
        Assert.Equal(1250, result.GetProperty("lines")[0].GetProperty("start").GetInt32());
        Assert.Equal("Hello", result.GetProperty("lines")[0].GetProperty("text").GetString());
    }

    [Fact]
    public async Task LibraryLyricsUseThePlayingSongsOwnCatalogIdAndKeepTimedLinesAcrossResponseShapes()
    {
        var result = await RunPageWithFakeMusicKitAsync("""
            const paths = [];
            globalThis.DOMParser = class {
              parseFromString(xml) {
                return { getElementsByTagNameNS: (ns, tag) => tag !== "p" ? [] : [
                  {textContent:" ", getAttribute: () => ""},
                  {textContent:"Test", getAttribute: k => k === "begin" && xml === "timed" ? "00:03.25" : ""}
                ] };
              }
            };
            window.MusicKit = {
              configure: async () => ({
                isAuthorized: true,
                nowPlayingItem: {id: "i.a", attributes: {playParams: {catalogId: "123"}}},
                api: { music: async path => {
                  paths.push(path);
                  if (path.startsWith("/v1/me/"))
                    return {data: [{relationships: {catalog: {data: [{id: "987"}]}}}]};
                  const ttml = path.includes("/123/syllable") ? "plain" : "timed";
                  return {data: [{attributes: {ttml}}]};
                }}
              })
            };
            /*RUN*/
            (async () => {
              const first = await window.__exoMK.view("lyrics", {uri:"am:library-songs:i.a"});
              const other = await window.__exoMK.view("lyrics", {uri:"am:library-songs:i.b"});
              return {paths, first, other};
            })()
            """);
        var paths = result.GetProperty("paths").EnumerateArray().Select(p => p.GetString()).ToArray();
        Assert.Equal(["/v1/catalog/us/songs/123/syllable-lyrics", "/v1/catalog/us/songs/123/lyrics",
            "/v1/me/library/songs/i.b", "/v1/catalog/us/songs/987/syllable-lyrics"], paths);
        foreach (var key in new[] { "first", "other" })
        {
            var page = result.GetProperty(key);
            Assert.True(page.GetProperty("synced").GetBoolean());
            Assert.Equal(3250, Assert.Single(page.GetProperty("lines").EnumerateArray()).GetProperty("start").GetInt32());
        }
    }

    [Fact]
    public async Task APlaybackClockEventConfirmsMusicWithoutWaitingForAHiddenPageTimer()
    {
        var result = await RunPageWithFakeMusicKitAsync("""
            const listeners = new Map();
            let ticks = 0;
            const player = {
              isAuthorized: true, playbackState: 1, isPlaying: false, currentPlaybackTime: 0,
              addEventListener(k, fn) { if (!listeners.has(k)) listeners.set(k, new Set()); listeners.get(k).add(fn); },
              removeEventListener(k, fn) { listeners.get(k)?.delete(fn); },
              async setQueue(q) {
                setImmediate(() => {
                  this.isPlaying = true; this.playbackState = 2; this.currentPlaybackTime = 0.25;
                  for (const fn of listeners.get("playbackTimeDidChange") || []) fn();
                });
              }
            };
            window.MusicKit = { configure: async () => player };
            const timer = globalThis.setInterval;
            globalThis.setInterval = fn => timer(() => { ticks++; fn(); }, 250);
            /*RUN*/
            window.__exoMK.playSongs(["123"], 0).then(r => ({
              ...r, ticks, remaining: [...listeners.values()].reduce((sum, set) => sum + set.size, 0)
            }))
            """);
        Assert.True(result.GetProperty("ok").GetBoolean());
        Assert.Equal(0, result.GetProperty("ticks").GetInt32());
        Assert.Equal(0, result.GetProperty("remaining").GetInt32());
    }

    [Fact]
    public async Task SameQueueJumpWaitsForTheSelectedSongAndKeepsTheNextTrack()
    {
        var result = await RunPageWithFakeMusicKitAsync("""
            const songs = ['i.a', 'i.b', 'i.c'].map(id => ({ id, type: 'library-songs' }));
            const listeners = new Set(), loads = [], jumps = [];
            let advanced = false;
            const player = {
              isAuthorized: true, isPlaying: true, playbackState: 2, currentPlaybackTime: 87,
              shuffleMode: 0, queue: { items: [] },
              addEventListener(k, f) { if (k === 'playbackTimeDidChange') listeners.add(f); },
              removeEventListener(k, f) { listeners.delete(f); },
              async setQueue(q) {
                loads.push(q.startWith);
                this.queue.items = q.items.map(it => ({ id: it.id, type: 'librarySong' }));
                this.nowPlayingItemIndex = q.startWith;
                this.nowPlayingItem = this.queue.items[q.startWith];
              },
              async changeToMediaAtIndex(at) {
                jumps.push(at);
                this.nowPlayingItemIndex = at;
                setImmediate(() => {
                  this.nowPlayingItem = this.queue.items[at];
                  this.currentPlaybackTime = 0.25;
                  advanced = true;
                  for (const f of listeners) f();
                });
              }
            };
            window.MusicKit = { configure: async () => player };
            /*RUN*/
            (async () => {
              const mk = window.__exoMK;
              const first = await mk.playItems(songs, 0);
              const next = await mk.playItems(songs, 1);
              const queue = await mk.view('queue');
              return { ok: first.ok && next.ok, advanced, loads, jumps, waiting: listeners.size,
                current: queue.current.uri, following: queue.queued[0].uri };
            })()
            """);
        Assert.True(result.GetProperty("ok").GetBoolean());
        Assert.Equal("[0]", result.GetProperty("loads").GetRawText());
        Assert.Equal("[1]", result.GetProperty("jumps").GetRawText());
        Assert.True(result.GetProperty("advanced").GetBoolean());
        Assert.Equal(0, result.GetProperty("waiting").GetInt32());
        Assert.Equal("am:library-songs:i.b", result.GetProperty("current").GetString());
        Assert.Equal("am:library-songs:i.c", result.GetProperty("following").GetString());
    }

    [Fact]
    public async Task ReorderedEditedShuffledAndRestartedQueuesReloadAndARejectedJumpRecovers()
    {
        var result = await RunPageWithFakeMusicKitAsync("""
            const actions = [];
            const player = {
              isAuthorized: true, isPlaying: true, playbackState: 2, currentPlaybackTime: 0.25,
              shuffleMode: 0, queue: { items: [] },
              async setQueue(q) {
                actions.push('load:' + q.startWith);
                this.queue.items = q.songs.map(id => ({ id, type: 'song' }));
                this.nowPlayingItemIndex = q.startWith;
                this.nowPlayingItem = this.queue.items[q.startWith];
              },
              async changeToMediaAtIndex(at) {
                actions.push('jump:' + at);
                throw new Error('queue expired');
              }
            };
            window.MusicKit = { configure: async () => player };
            /*RUN*/
            (async () => {
              const ids = ['1', '2', '3'], replies = [];
              async function play(i) { replies.push(await window.__exoMK.playSongs(ids, i)); }
              await play(0);
              player.queue.items.reverse();
              await play(1);
              player.queue.items[0].id = '4';
              await play(2);
              player.queue.items.push({ id: '5' });
              await play(0);
              player.shuffleMode = 1;
              await play(1);
              player.shuffleMode = 0;
              await play(1);
              await play(2);
              return { actions, ok: replies.every(r => r.ok), playing: player.nowPlayingItem.id };
            })()
            """);
        Assert.True(result.GetProperty("ok").GetBoolean());
        Assert.Equal("3", result.GetProperty("playing").GetString());
        Assert.Equal("""["load:0","load:1","load:2","load:0","load:1","load:1","jump:2","load:2"]""",
            result.GetProperty("actions").GetRawText());
    }

    [Fact]
    public async Task LateJumpFailureCannotReloadOverANewerPlayRequest()
    {
        var result = await RunPageWithFakeMusicKitAsync("""
            let rejectJump;
            const loads = [];
            const player = {
              isAuthorized: true, isPlaying: true, playbackState: 2, currentPlaybackTime: 1,
              shuffleMode: 0, nowPlayingItemIndex: 0, nowPlayingItem: { id: '1' },
              queue: { items: [{ id: '1' }, { id: '2' }] },
              async setQueue(q) {
                loads.push(q.songs[0]);
                this.nowPlayingItem = { id: q.songs[0] };
              },
              changeToMediaAtIndex() { return new Promise((_, reject) => { rejectJump = reject; }); }
            };
            window.MusicKit = { configure: async () => player };
            /*RUN*/
            (async () => {
              const old = window.__exoMK.playSongs(['1', '2'], 1);
              const current = await window.__exoMK.playSongs(['3', '4'], 0);
              rejectJump(new Error('queue changed'));
              return { loads, replaced: (await old).ok === false, ok: current.ok };
            })()
            """);
        Assert.True(result.GetProperty("ok").GetBoolean());
        Assert.True(result.GetProperty("replaced").GetBoolean());
        Assert.Equal("""["3"]""", result.GetProperty("loads").GetRawText());
    }

    private static string? FindNodeExecutable() =>
        Environment.GetEnvironmentVariable("PATH")?
            .Split(Path.PathSeparator, StringSplitOptions.RemoveEmptyEntries)
            .Select(dir => Path.Combine(dir, "node.exe"))
            .FirstOrDefault(File.Exists);

    private static string ExtractPageScripts()
    {
        var html = AppleMusicPage.PageHtml;
        var scripts = new List<string>();
        var idx = 0;
        while ((idx = html.IndexOf("<script>", idx, StringComparison.Ordinal)) >= 0)
        {
            var start = idx + "<script>".Length;
            var end = html.IndexOf("</script>", start, StringComparison.Ordinal);
            if (end < 0) break;
            scripts.Add(html[start..end]);
            idx = end + "</script>".Length;
        }
        return string.Join("\n", scripts);
    }

    private static async Task<JsonElement> RunPageWithFakeMusicKitAsync(string scenarioJs)
    {
        var node = FindNodeExecutable();
        Assert.NotNull(node);
        var runner = """
            const window = globalThis;
            window.localStorage = { getItem: () => null, setItem: () => {} };
            const document = { addEventListener: () => {} };
            globalThis.document = document;
            __SCENARIO_SETUP__
            __PAGE_SCRIPTS__
            (async () => {
              await window.__exoMK.configure("dev.token.value");
              const res = await (__SCENARIO_RUN__);
              process.stdout.write(JSON.stringify(res));
            })().catch(e => {
              process.stderr.write(String(e && e.stack || e));
              process.exit(1);
            });
            """
            .Replace("__PAGE_SCRIPTS__", ExtractPageScripts(), StringComparison.Ordinal)
            .Replace("__SCENARIO_SETUP__", scenarioJs.Split("/*RUN*/")[0], StringComparison.Ordinal)
            .Replace("__SCENARIO_RUN__", scenarioJs.Split("/*RUN*/")[1], StringComparison.Ordinal);

        var psi = new System.Diagnostics.ProcessStartInfo(node!)
        {
            RedirectStandardInput = true,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            UseShellExecute = false,
            CreateNoWindow = true,
        };
        psi.ArgumentList.Add("-");
        using var proc = System.Diagnostics.Process.Start(psi)!;
        await proc.StandardInput.WriteAsync(runner);
        proc.StandardInput.Close();
        var stdout = await proc.StandardOutput.ReadToEndAsync();
        var stderr = await proc.StandardError.ReadToEndAsync();
        await proc.WaitForExitAsync(TestContext.Current.CancellationToken);
        Assert.True(proc.ExitCode == 0, "node failed: " + stderr);
        using var doc = JsonDocument.Parse(stdout);
        return doc.RootElement.Clone();
    }

    [Fact]
    public async Task FakeMusicKitReportsAllPlaybackFailureShapesWithHttpDiagnosticsAndNoTokens()
    {
        var http401 = await RunPageWithFakeMusicKitAsync("""
            window.fetch = async (url) => ({
              ok: false, status: 401,
              headers: { get: () => '' },
              clone() { return { text: async () => '' }; },
              json: async () => { throw new SyntaxError('Unexpected end of JSON input'); }
            });
            window.MusicKit = {
              configure: async () => ({
                isAuthorized: true, isPlaying: false, playbackState: 0,
                addEventListener() {}, removeEventListener() {},
                async play() {},
                async setQueue(q) {
                  const u = 'https://api.music.apple.com/v1/me/library/songs/?ids=' + q.songs.join('&ids=');
                  const r = await window.fetch(u);
                  try { await r.json(); } catch (_) {
                    const err = new Error('Unable to read body as JSON for ' + u);
                    err.name = 'REQUEST_ERROR'; err.errorCode = 'REQUEST_ERROR';
                    throw err;
                  }
                }
              })
            };
            /*RUN*/
            window.__exoMK.playSongs(['i.alpha', 'i.beta'], 0)
            """);
        Assert.False(http401.GetProperty("ok").GetBoolean());
        Assert.False(http401.GetProperty("libraryFetchFailed").GetBoolean());
        Assert.Equal(401, http401.GetProperty("httpStatus").GetInt32());
        Assert.Equal("token", http401.GetProperty("reason").GetString());
        Assert.DoesNotContain("REQUEST_ERROR: REQUEST_ERROR", http401.GetProperty("error").GetString());
        Assert.Contains("http=401", http401.GetProperty("error").GetString());

        var http404Html = await RunPageWithFakeMusicKitAsync("""
            window.fetch = async (url) => ({
              ok: false, status: 404,
              headers: { get: () => 'text/html' },
              clone() { return { text: async () => '<html>Not Found Bearer secret.jwt.token</html>' }; },
              json: async () => { throw new SyntaxError('Unexpected token <'); }
            });
            window.MusicKit = {
              configure: async () => ({
                isAuthorized: true, isPlaying: false, playbackState: 0,
                addEventListener() {}, removeEventListener() {},
                async play() {},
                async setQueue(q) {
                  const u = 'https://api.music.apple.com/v1/me/library/songs/?ids=' + q.songs[0];
                  const r = await window.fetch(u);
                  try { await r.json(); } catch (_) {
                    const err = new Error('Unable to read body as JSON for ' + u);
                    err.name = 'REQUEST_ERROR'; err.errorCode = 'REQUEST_ERROR';
                    throw err;
                  }
                }
              })
            };
            /*RUN*/
            window.__exoMK.playSongs(['i.alpha'], 0)
            """);
        Assert.False(http404Html.GetProperty("ok").GetBoolean());
        Assert.True(http404Html.GetProperty("libraryFetchFailed").GetBoolean());
        Assert.Equal(404, http404Html.GetProperty("httpStatus").GetInt32());
        Assert.Equal("library", http404Html.GetProperty("reason").GetString());
        Assert.Contains("Not Found", http404Html.GetProperty("httpBody").GetString());
        Assert.DoesNotContain("secret.jwt.token", http404Html.GetProperty("httpBody").GetString());

        var http403 = await RunPageWithFakeMusicKitAsync("""
            window.fetch = async (url) => ({
              ok: false, status: 403,
              headers: { get: () => 'application/json' },
              clone() { return { text: async () => '{"errors":[{"code":"40300","title":"Forbidden"}]}' }; }
            });
            window.MusicKit = {
              configure: async () => ({
                isAuthorized: false, isPlaying: false, playbackState: 0,
                addEventListener() {}, removeEventListener() {},
                async play() {},
                async setQueue(q) {
                  await window.fetch('https://api.music.apple.com/v1/me/library/songs/?ids=' + q.songs[0]);
                  const err = new Error('Forbidden');
                  err.errorCode = 'ACCESS_DENIED';
                  throw err;
                }
              })
            };
            /*RUN*/
            window.__exoMK.playSongs(['i.alpha'], 0)
            """);
        Assert.False(http403.GetProperty("ok").GetBoolean());
        Assert.Equal(403, http403.GetProperty("httpStatus").GetInt32());
        Assert.Equal("auth", http403.GetProperty("reason").GetString());
        Assert.Contains("40300", http403.GetProperty("httpBody").GetString());

        var corsErr = await RunPageWithFakeMusicKitAsync("""
            window.fetch = async () => { throw new TypeError('Failed to fetch'); };
            window.MusicKit = {
              configure: async () => ({
                isAuthorized: true, isPlaying: false, playbackState: 0,
                addEventListener() {}, removeEventListener() {},
                async play() {},
                async setQueue(q) {
                  try { await window.fetch('https://api.music.apple.com/v1/me/library/songs/?ids=' + q.songs[0]); }
                  catch (_) {
                    const err = new Error('Unable to complete request');
                    err.name = 'NETWORK_ERROR';
                    throw err;
                  }
                }
              })
            };
            /*RUN*/
            window.__exoMK.playSongs(['i.alpha'], 0)
            """);
        Assert.False(corsErr.GetProperty("ok").GetBoolean());
        Assert.True(corsErr.GetProperty("libraryFetchFailed").GetBoolean());
        Assert.Equal(0, corsErr.GetProperty("httpStatus").GetInt32());
        Assert.Equal("network", corsErr.GetProperty("reason").GetString());

        var drmErr = await RunPageWithFakeMusicKitAsync("""
            window.fetch = async () => ({ ok: true, status: 200, headers: { get: () => 'application/json' }, clone() { return { text: async () => '{}' }; } });
            window.MusicKit = {
              configure: async () => {
                const listeners = {};
                return {
                  isAuthorized: true, isPlaying: false, playbackState: 0,
                  addEventListener(k, fn) { listeners[k] = fn; },
                  removeEventListener(k) { delete listeners[k]; },
                  async setQueue() { if (listeners.mediaPlaybackError) listeners.mediaPlaybackError({ errorCode: 'MEDIA_LICENSE', message: 'DRM refused' }); },
                  async play() {}
                };
              }
            };
            /*RUN*/
            window.__exoMK.playSongs(['1440857781'], 0)
            """);
        Assert.False(drmErr.GetProperty("ok").GetBoolean());
        Assert.Equal("license", drmErr.GetProperty("reason").GetString());

        var autoplayErr = await RunPageWithFakeMusicKitAsync("""
            window.fetch = async () => ({ ok: true, status: 200, headers: { get: () => 'application/json' }, clone() { return { text: async () => '{}' }; } });
            let queueCalls = 0;
            window.MusicKit = {
              configure: async () => ({
                isAuthorized: true, isPlaying: false, playbackState: 0,
                addEventListener() {}, removeEventListener() {},
                async setQueue(q) {
                  queueCalls++;
                  if (q.startPlaying) { const e = new Error('user didn\'t interact'); e.name = 'NotAllowedError'; throw e; }
                },
                async play() { const e = new Error('autoplay blocked'); e.name = 'NotAllowedError'; throw e; }
              })
            };
            /*RUN*/
            window.__exoMK.playSongs(['1440857781'], 0).then(r => Object.assign(r, { queueCalls }))
            """);
        Assert.False(autoplayErr.GetProperty("ok").GetBoolean());
        Assert.Equal("autoplay", autoplayErr.GetProperty("reason").GetString());
        Assert.Equal(2, autoplayErr.GetProperty("queueCalls").GetInt32());
    }

    private sealed class ApiScriptHandler(Func<HttpRequestMessage, HttpResponseMessage> respond) : HttpMessageHandler
    {
        internal readonly List<string> Urls = [];

        protected override Task<HttpResponseMessage> SendAsync(HttpRequestMessage request, CancellationToken cancellationToken)
        {
            Urls.Add(request.RequestUri!.PathAndQuery);
            return Task.FromResult(respond(request));
        }
    }

    [Fact]
    public async Task LibrarySongsAlbumsAndPlaylistsPlayFirstTryViaItemsResourcesAndFallbackOnFailure()
    {
        var handler = new ApiScriptHandler(req =>
        {
            var pq = req.RequestUri!.PathAndQuery;
            if (pq.StartsWith("/v1/me/library/songs?", StringComparison.Ordinal) && pq.Contains("limit=100"))
            {
                return new HttpResponseMessage(HttpStatusCode.OK)
                {
                    Content = new StringContent("""
                    {
                      "data": [
                        {
                          "id": "i.first",
                          "type": "library-songs",
                          "attributes": { "name": "Alpha", "artistName": "One", "playParams": { "id": "i.first", "isLibrary": true, "kind": "song", "catalogId": "10001" } }
                        },
                        {
                          "id": "i.second",
                          "type": "library-songs",
                          "attributes": { "name": "Beta", "artistName": "Two", "playParams": { "id": "i.second", "isLibrary": true, "kind": "song" } },
                          "relationships": { "catalog": { "data": [{ "id": "10002", "type": "songs" }] } }
                        },
                        {
                          "id": "i.uploaded",
                          "type": "library-songs",
                          "attributes": { "name": "Gamma Upload", "artistName": "Local", "playParams": { "id": "i.uploaded", "isLibrary": true, "kind": "song" } }
                        },
                        {
                          "id": "i.dead",
                          "type": "library-songs",
                          "attributes": { "name": "Delta Missing", "artistName": "None" }
                        }
                      ],
                      "meta": { "total": 4 }
                    }
                    """, Encoding.UTF8, "application/json"),
                };
            }
            if (pq.StartsWith("/v1/me/library/albums/l.alb1/tracks?", StringComparison.Ordinal))
            {
                return new HttpResponseMessage(HttpStatusCode.OK)
                {
                    Content = new StringContent("""
                    {
                      "data": [
                        { "id": "i.dead1", "type": "library-songs", "attributes": { "name": "Unplayable Intro" } },
                        { "id": "i.a1", "type": "library-songs", "attributes": { "name": "Track 1", "playParams": { "id": "i.a1", "isLibrary": true, "kind": "song", "catalogId": "8001" } } },
                        { "id": "i.a2", "type": "library-songs", "attributes": { "name": "Uploaded Track 2", "playParams": { "id": "i.a2", "isLibrary": true, "kind": "song" } } }
                      ]
                    }
                    """, Encoding.UTF8, "application/json"),
                };
            }
            if (pq.StartsWith("/v1/me/library/playlists/p.mine/tracks?", StringComparison.Ordinal))
            {
                return new HttpResponseMessage(HttpStatusCode.OK)
                {
                    Content = new StringContent("""
                    {
                      "data": [
                        { "id": "i.t1", "type": "library-songs", "attributes": { "name": "T1", "playParams": { "id": "i.t1", "catalogId": "7001" } } },
                        { "id": "i.t2", "type": "library-songs", "attributes": { "name": "T2", "playParams": { "id": "i.t2", "catalogId": "7002" } } }
                      ]
                    }
                    """, Encoding.UTF8, "application/json"),
                };
            }
            if (pq.StartsWith("/v1/me/library/songs?", StringComparison.Ordinal) && pq.Contains("ids=i.solo"))
            {
                return new HttpResponseMessage(HttpStatusCode.OK)
                {
                    Content = new StringContent("""{"data":[{"id":"i.solo","type":"library-songs","attributes":{"name":"Solo","playParams":{"id":"i.solo","isLibrary":true,"kind":"song","catalogId":"55501"}}}]}""", Encoding.UTF8, "application/json"),
                };
            }
            return new HttpResponseMessage(HttpStatusCode.NotFound);
        });
        using var http = ExoHttp.Create(TimeSpan.FromSeconds(5), handler);
        using var client = new AppleMusicApiClient(() => Task.FromResult<string?>("dev.tok.sig"), () => "user_token_valid_1234567890", http);

        var firstTryExprs = new List<string>();
        var firstTry = await MusicEngineService.ExecuteApplePlayAsync(
            client,
            (expr, _) => { firstTryExprs.Add(expr); return Task.FromResult<JsonElement?>(JsonDocument.Parse("""{"ok":true}""").RootElement.Clone()); },
            "play", "am:library-songs:i.second", "am:library-songs:all", 1, null, null, "title|", TestContext.Current.CancellationToken);
        Assert.True(firstTry.Ok);
        Assert.Single(firstTryExprs);
        Assert.Contains("playItems(", firstTryExprs[0]);
        Assert.Contains("\"catalogId\":\"10002\"", firstTryExprs[0]);
        Assert.Contains("i.uploaded", firstTryExprs[0]);
        Assert.DoesNotContain("i.dead", firstTryExprs[0]);

        var deadCalls = 0;
        var deadRes = await MusicEngineService.ExecuteApplePlayAsync(
            client,
            (_, _) => { deadCalls++; return Task.FromResult<JsonElement?>(JsonDocument.Parse("""{"ok":true}""").RootElement.Clone()); },
            "play", "am:library-songs:i.dead", "am:library-songs:all", 3, null, null, "title|", TestContext.Current.CancellationToken);
        Assert.False(deadRes.Ok);
        Assert.Equal(0, deadCalls);
        Assert.Contains("Delta Missing", deadRes.Message);
        Assert.Contains("stream", deadRes.Message);

        var uploadedFail = await MusicEngineService.ExecuteApplePlayAsync(
            client,
            (_, _) => Task.FromResult<JsonElement?>(JsonDocument.Parse("""{"ok":false,"error":"webPlayback rejected","reason":"library","libraryFetchFailed":true,"httpStatus":404,"httpBody":""}""").RootElement.Clone()),
            "play", "am:library-songs:i.uploaded", "am:library-songs:all", 2, null, null, "title|", TestContext.Current.CancellationToken);
        Assert.False(uploadedFail.Ok);
        Assert.Contains("Gamma Upload", uploadedFail.Message);
        Assert.Contains("uploaded or matched", uploadedFail.Message);

        var albExprs = new List<string>();
        var albRes = await MusicEngineService.ExecuteApplePlayAsync(
            client,
            (expr, _) => { albExprs.Add(expr); return Task.FromResult<JsonElement?>(JsonDocument.Parse("""{"ok":true}""").RootElement.Clone()); },
            "play", null, "am:library-albums:l.alb1", null, null, null, null, TestContext.Current.CancellationToken);
        Assert.True(albRes.Ok);
        Assert.Single(albExprs);
        Assert.Contains("playItems(", albExprs[0]);
        Assert.Contains("i.a1", albExprs[0]);
        Assert.Contains("i.a2", albExprs[0]);
        Assert.DoesNotContain("i.dead1", albExprs[0]);

        var plExprs = new List<string>();
        var plRes = await MusicEngineService.ExecuteApplePlayAsync(
            client,
            (expr, _) =>
            {
                plExprs.Add(expr);
                var json = expr.Contains("playItems(", StringComparison.Ordinal)
                    ? """{"ok":false,"error":"REQUEST_ERROR","reason":"library","libraryFetchFailed":true,"httpStatus":500,"httpBody":"err"}"""
                    : """{"ok":true}""";
                return Task.FromResult<JsonElement?>(JsonDocument.Parse(json).RootElement.Clone());
            },
            "play", "am:library-songs:i.t2", "am:library-playlists:p.mine", 1, null, null, null, TestContext.Current.CancellationToken);
        Assert.True(plRes.Ok);
        Assert.Equal(2, plExprs.Count);
        Assert.Contains("playItems(", plExprs[0]);
        Assert.Contains("[\"7001\",\"7002\"],1", plExprs[1]);

        var soloExprs = new List<string>();
        var soloRes = await MusicEngineService.ExecuteApplePlayAsync(
            client,
            (expr, _) =>
            {
                soloExprs.Add(expr);
                var json = expr.Contains("playItems(", StringComparison.Ordinal)
                    ? """{"ok":false,"error":"REQUEST_ERROR","reason":"library","libraryFetchFailed":true,"httpStatus":404,"httpBody":""}"""
                    : """{"ok":true}""";
                return Task.FromResult<JsonElement?>(JsonDocument.Parse(json).RootElement.Clone());
            },
            "play", "am:library-songs:i.solo", null, null, null, null, null, TestContext.Current.CancellationToken);
        Assert.True(soloRes.Ok);
        Assert.Equal(2, soloExprs.Count);
        Assert.Contains("playItems(", soloExprs[0]);
        Assert.Contains("am:songs:55501", soloExprs[1]);
    }

    [Fact]
    public async Task PlayItemsBypassesBrokenLibrarySongsRouteAndPlaysCatalogAndUploadedSongsInNode()
    {
        var res = await RunPageWithFakeMusicKitAsync("""
            const fetchedUrls = [];
            const webPlaybackPayloads = [];
            window.fetch = async (input, init) => {
              const url = typeof input === 'string' ? input : (input && (input.href || input.url)) || '';
              fetchedUrls.push(url);
              if (url.includes('/v1/me/library/songs/')) {
                return { ok: false, status: 400, headers: { get: () => '' }, clone() { return { text: async () => '' }; }, json: async () => { throw new SyntaxError('empty'); } };
              }
              if (url.includes('webPlayback')) {
                webPlaybackPayloads.push(JSON.parse(init.body));
                return { ok: true, status: 200, headers: { get: () => 'application/json' }, clone() { return { text: async () => '{"songList":[{"songId":"1"}]}' }; }, json: async () => ({ songList: [{ songId: '1' }] }) };
              }
              return { ok: true, status: 200, headers: { get: () => 'application/json' }, clone() { return { text: async () => '{}' }; }, json: async () => ({}) };
            };
            let currentItem = null;
            window.MusicKit = {
              configure: async () => ({
                isAuthorized: true, isPlaying: false, playbackState: 0, currentPlaybackTime: 0,
                addEventListener() {}, removeEventListener() {},
                async setQueue(q) {
                  if (q.songs && q.songs.some(id => /^i\./.test(id))) {
                    const u = 'https://api.music.apple.com/v1/me/library/songs/?ids=' + q.songs.join('&ids=');
                    const r = await window.fetch(u);
                    await r.json();
                  }
                  if (Array.isArray(q.items)) {
                    currentItem = q.items[q.startWith || 0];
                    if (q.startPlaying) await this.play();
                  }
                },
                async play() {
                  const pp = currentItem.attributes.playParams;
                  const payload = { universalLibraryId: pp.id };
                  if (pp.catalogId) payload.subscriptionAdamId = pp.catalogId;
                  const r = await window.fetch('https://play.itunes.apple.com/WebObjects/MZPlay.woa/wa/webPlayback', {
                    method: 'POST', body: JSON.stringify(payload), headers: { Authorization: 'Bearer tok' }
                  });
                  if (!r.ok) throw new Error('webPlayback failed');
                  this.isPlaying = true; this.playbackState = 2; this.currentPlaybackTime = 0.5;
                }
              })
            };
            /*RUN*/
            (async () => {
              const catOk = await window.__exoMK.playItems([
                { id: 'i.cat1', type: 'library-songs', attributes: { name: 'Cat Song', playParams: { id: 'i.cat1', isLibrary: true, kind: 'song', catalogId: '99901' } } }
              ], 0);
              const upOk = await window.__exoMK.playItems([
                { id: 'i.up1', type: 'library-songs', attributes: { name: 'Uploaded Song', playParams: { id: 'i.up1', isLibrary: true, kind: 'song' } } }
              ], 0);
              return { catOk, upOk, fetchedUrls, webPlaybackPayloads };
            })()
            """);

        Assert.Equal(JsonValueKind.Object, res.GetProperty("catOk").ValueKind);
        Assert.True(res.GetProperty("catOk").GetProperty("ok").GetBoolean());
        Assert.Equal(JsonValueKind.Object, res.GetProperty("upOk").ValueKind);
        Assert.True(res.GetProperty("upOk").GetProperty("ok").GetBoolean());
        var urls = res.GetProperty("fetchedUrls").EnumerateArray().Select(e => e.GetString()!).ToList();
        Assert.DoesNotContain(urls, u => u.Contains("/v1/me/library/songs/", StringComparison.Ordinal));
        var payloads = res.GetProperty("webPlaybackPayloads").EnumerateArray().ToList();
        Assert.Equal(2, payloads.Count);
        Assert.Equal("99901", payloads[0].GetProperty("subscriptionAdamId").GetString());
        Assert.Equal("i.up1", payloads[1].GetProperty("universalLibraryId").GetString());
    }

    [Fact]
    public async Task InPlaceFetchRotationKeepsPlaybackAndLicensesAliveAcrossMultipleTokenLifetimesAndSleepResume()
    {
        var result = await RunPageWithFakeMusicKitAsync("""
            function makeJwt(expSec) {
              const b64 = (obj) => Buffer.from(JSON.stringify(obj)).toString('base64url');
              return b64({ alg: 'ES256', kid: 'KEY0000000', typ: 'JWT' }) + '.' +
                     b64({ iss: 'TEAM000000', iat: expSec - 21600, exp: expSec, origin: ['https://music.exo.local'] }) + '.' +
                     'sig_' + expSec;
            }
            function readExp(authHeader) {
              const m = /^Bearer\s+([^.\s]+)\.([^.\s]+)\.([^.\s]+)$/.exec(String(authHeader || ''));
              if (!m) return -1;
              return JSON.parse(Buffer.from(m[2], 'base64url').toString('utf8')).exp;
            }
            let fakeClockSec = 1700000000;
            const observed = [];
            window.fetch = async (input, init) => {
              const url = typeof input === 'string' ? input : (input && (input.href || input.url)) || '';
              const hdrs = (init && init.headers) || (input && input.headers) || null;
              let auth = '';
              if (hdrs) {
                if (typeof hdrs.get === 'function') auth = hdrs.get('authorization') || '';
                else auth = hdrs.Authorization || hdrs.authorization || '';
              }
              observed.push({ url, auth, clock: fakeClockSec });
              if (url.startsWith('https://example.com/') || url.includes('widevine-cert')) {
                return { ok: true, status: 200, headers: { get: () => 'application/octet-stream' }, clone() { return { text: async () => '' }; }, json: async () => ({}) };
              }
              const exp = readExp(auth);
              if (exp <= fakeClockSec) {
                return { ok: false, status: 401, headers: { get: () => 'application/json' }, clone() { return { text: async () => '{"error":"expired"}' }; }, json: async () => ({ error: 'expired' }) };
              }
              return { ok: true, status: 200, headers: { get: () => 'application/json' }, clone() { return { text: async () => '{"ok":true}' }; }, json: async () => ({ ok: true }) };
            };
            let privateKnToken = null;
            let inst = null;
            window.MusicKit = {
              getInstance: () => inst,
              configure: async (opts) => {
                privateKnToken = opts.developerToken;
                const mkFetch = window.fetch;
                inst = {
                  get developerToken() { return privateKnToken; },
                  isAuthorized: true, isPlaying: false, playbackState: 0, currentPlaybackTime: 0,
                  nowPlayingItem: null,
                  addEventListener() {}, removeEventListener() {},
                  async setQueue(q) {
                    const r = await mkFetch('https://api.music.apple.com/v1/catalog/us/songs?ids=1', { headers: new Headers({ Authorization: 'Bearer ' + privateKnToken }) });
                    if (!r.ok) throw new Error('API ' + r.status);
                    this.nowPlayingItem = { id: '1' };
                  },
                  async play() {
                    const wp = await mkFetch('https://play.itunes.apple.com/WebObjects/MZPlay.woa/wa/webPlayback', {
                      method: 'POST', headers: new Headers({ Authorization: 'Bearer ' + privateKnToken, 'X-Apple-Music-User-Token': 'u' })
                    });
                    if (!wp.ok) throw new Error('webPlayback ' + wp.status);
                    const lic = await mkFetch(new URL('https://play.itunes.apple.com/WebObjects/MZPlay.woa/wa/acquireWebPlaybackLicense'), {
                      method: 'POST', headers: { Authorization: 'Bearer ' + privateKnToken }
                    });
                    if (!lic.ok) throw new Error('license ' + lic.status);
                    this.isPlaying = true; this.playbackState = 2; this.currentPlaybackTime = 1.5;
                  },
                  async nextAndLicenseAndHls() {
                    const api = await mkFetch(new Request('https://api.music.apple.com/v1/me/account', { headers: { Authorization: 'Bearer ' + privateKnToken } }));
                    const wp = await mkFetch('https://play.itunes.apple.com/WebObjects/MZPlay.woa/wa/webPlayback', { method: 'POST', headers: new Headers({ Authorization: 'Bearer ' + privateKnToken }) });
                    const lic = await mkFetch('https://play.itunes.apple.com/WebObjects/MZPlay.woa/wa/acquireWebPlaybackLicense', { method: 'POST', headers: new Headers({ Authorization: 'Bearer ' + privateKnToken }) });
                    const hls = await mkFetch('https://aod-ssl.itunes.apple.com/manifest.m3u8', { headers: new Headers({ Authorization: 'Bearer ' + privateKnToken }) });
                    const cert = await mkFetch('https://play.itunes.apple.com/widevine-cert.der');
                    const third = await mkFetch('https://example.com/probe', { headers: { Authorization: 'Bearer third-party' } });
                    return { api: api.status, wp: wp.status, lic: lic.status, hls: hls.status, cert: cert.status, third: third.status };
                  }
                };
                return inst;
              }
            };
            /*RUN*/
            (async () => {
              const t1 = makeJwt(1700000000 + 21600);
              const t2 = makeJwt(1700000000 + 18600 + 21600);
              const t3 = makeJwt(1700000000 + 52200 + 21600);
              const r1 = await window.__exoMK.configure(t1);
              const play1 = await window.__exoMK.playSongs(['1'], 0);
              const playingBeforeRotate = inst.isPlaying;
              fakeClockSec = 1700000000 + 900;
              const at15m = await inst.nextAndLicenseAndHls();
              fakeClockSec = 1700000000 + 3600;
              const at1h = await inst.nextAndLicenseAndHls();
              fakeClockSec = 1700000000 + 18600;
              const r2 = await window.__exoMK.configure(t2);
              const playingAfterRotate = inst.isPlaying;
              fakeClockSec = 1700000000 + 23400;
              const at6h30m = await inst.nextAndLicenseAndHls();
              fakeClockSec = 1700000000 + 52200;
              const beforeResumeRefresh = await inst.nextAndLicenseAndHls();
              const r3 = await window.__exoMK.configure(t3);
              const afterResumeRefresh = await inst.nextAndLicenseAndHls();
              const certCall = observed.find(o => o.url.includes('widevine-cert'));
              const thirdCall = observed.find(o => o.url.startsWith('https://example.com/'));
              return {
                r1, r2, r3, play1Ok: play1 === true || play1.ok === true,
                playingBeforeRotate, playingAfterRotate,
                at15m, at1h, at6h30m, beforeResumeRefresh, afterResumeRefresh,
                certAuth: certCall ? certCall.auth : 'missing',
                thirdAuth: thirdCall ? thirdCall.auth : 'missing'
              };
            })()
            """);

        Assert.True(result.GetProperty("r1").GetBoolean());
        Assert.True(result.GetProperty("r2").GetBoolean());
        Assert.True(result.GetProperty("r3").GetBoolean());
        Assert.True(result.GetProperty("play1Ok").GetBoolean());
        Assert.True(result.GetProperty("playingBeforeRotate").GetBoolean());
        Assert.True(result.GetProperty("playingAfterRotate").GetBoolean());

        foreach (var checkpoint in new[] { "at15m", "at1h", "at6h30m", "afterResumeRefresh" })
        {
            var cp = result.GetProperty(checkpoint);
            Assert.Equal(200, cp.GetProperty("api").GetInt32());
            Assert.Equal(200, cp.GetProperty("wp").GetInt32());
            Assert.Equal(200, cp.GetProperty("lic").GetInt32());
            Assert.Equal(200, cp.GetProperty("hls").GetInt32());
        }
        Assert.Equal(401, result.GetProperty("beforeResumeRefresh").GetProperty("wp").GetInt32());
        Assert.Equal(401, result.GetProperty("beforeResumeRefresh").GetProperty("lic").GetInt32());
        Assert.Equal("", result.GetProperty("certAuth").GetString());
        Assert.Equal("Bearer third-party", result.GetProperty("thirdAuth").GetString());
    }

    [Fact]
    public async Task FetchDiagCapturesPlaybackAndLicenseHostFailuresRedactsTokensAndStripsSearchQueries()
    {
        var opaqueSecret = new string('Q', 110) + "==";
        var res = await RunPageWithFakeMusicKitAsync($$"""
            window.fetch = async (input) => {
              const url = typeof input === 'string' ? input : (input && (input.href || input.url)) || '';
              if (url.includes('acquireWebPlaybackLicense')) {
                return {
                  ok: false, status: 403,
                  headers: { get: () => 'application/json' },
                  clone() { return { text: async () => '{"failureType":"license","token":"{{opaqueSecret}}"}' }; }
                };
              }
              if (url.includes('/search')) {
                return {
                  ok: false, status: 500,
                  headers: { get: () => 'text/plain' },
                  clone() { return { text: async () => 'err' }; }
                };
              }
              return { ok: true, status: 200, headers: { get: () => 'application/json' }, clone() { return { text: async () => '{}' }; } };
            };
            window.MusicKit = {
              configure: async () => ({
                isAuthorized: true, isPlaying: false, playbackState: 0,
                addEventListener() {}, removeEventListener() {},
                async setQueue() {},
                async play() {
                  const r = await window.fetch(new URL('https://play.itunes.apple.com/WebObjects/MZPlay.woa/wa/acquireWebPlaybackLicense?a=secretval'));
                  if (!r.ok) throw new Error('playback failed');
                }
              })
            };
            /*RUN*/
            (async () => {
              const playFail = await window.__exoMK.playSongs(['1440857781'], 0);
              await window.fetch(new URL('https://api.music.apple.com/v1/catalog/us/search?term=my+private+query&types=songs'));
              await window.__exoMKFetchDiag.settle();
              const searchDiag = window.__exoMKFetchDiag.last();
              return { playFail, searchDiag };
            })()
            """);

        var playFail = res.GetProperty("playFail");
        Assert.False(playFail.GetProperty("ok").GetBoolean());
        Assert.Equal("license", playFail.GetProperty("reason").GetString());
        Assert.Equal(403, playFail.GetProperty("httpStatus").GetInt32());
        Assert.Contains("play.itunes.apple.com", playFail.GetProperty("httpUrl").GetString());
        Assert.DoesNotContain("secretval", playFail.GetProperty("httpUrl").GetString());
        Assert.DoesNotContain(opaqueSecret, playFail.GetProperty("httpBody").GetString());
        Assert.Contains("[redacted]", playFail.GetProperty("httpBody").GetString());

        var searchDiag = res.GetProperty("searchDiag");
        Assert.Equal(500, searchDiag.GetProperty("status").GetInt32());
        Assert.DoesNotContain("my+private+query", searchDiag.GetProperty("url").GetString());
        Assert.DoesNotContain("private", searchDiag.GetProperty("url").GetString());
        Assert.Contains("?term&types", searchDiag.GetProperty("url").GetString());
    }

    [Fact]
    public async Task LibraryQueueLicenseFailureIsReportedAsDrmNotAsALibraryFetchFailure()
    {
        var res = await RunPageWithFakeMusicKitAsync("""
            const urls = [];
            window.fetch = async (input) => {
              const url = typeof input === 'string' ? input : (input && (input.href || input.url)) || '';
              urls.push(url);
              if (url.includes('acquireWebPlaybackLicense'))
                return { ok: false, status: 403, headers: { get: () => 'application/json' }, clone() { return { text: async () => '{"failureType":"license"}' }; } };
              return { ok: true, status: 200, headers: { get: () => 'application/json' }, clone() { return { text: async () => '{}' }; } };
            };
            window.MusicKit = {
              configure: async () => ({
                isAuthorized: true, isPlaying: false, playbackState: 0, currentPlaybackTime: 0,
                addEventListener() {}, removeEventListener() {},
                async setQueue() { this.nowPlayingItem = { id: 'i.alpha' }; },
                async play() {
                  const r = await window.fetch('https://play.itunes.apple.com/WebObjects/MZPlay.woa/wa/acquireWebPlaybackLicense');
                  if (!r.ok) { const e = new Error('license refused'); e.errorCode = 'MEDIA_LICENSE'; throw e; }
                }
              })
            };
            /*RUN*/
            (async () => {
              const failed = await window.__exoMK.playSongs(['i.alpha'], 0);
              return { failed, urls };
            })()
            """);

        var failed = res.GetProperty("failed");
        Assert.False(failed.GetProperty("ok").GetBoolean());
        Assert.False(failed.GetProperty("libraryFetchFailed").GetBoolean());
        Assert.Equal("license", failed.GetProperty("reason").GetString());
        Assert.Equal(403, failed.GetProperty("httpStatus").GetInt32());
        Assert.Contains("acquireWebPlaybackLicense", failed.GetProperty("httpUrl").GetString());
        Assert.DoesNotContain(res.GetProperty("urls").EnumerateArray(), u => (u.GetString() ?? "").Contains("/v1/me/library/", StringComparison.Ordinal));
    }

    [Fact]
    public async Task CreateStationCardAndStationActionUseSetStationQueueWithFallback()
    {
        var modern = await RunPageWithFakeMusicKitAsync("""
            const stationCalls = [];
            const queueCalls = [];
            window.fetch = async () => ({ ok: true, status: 200, headers: { get: () => 'application/json' }, clone() { return { text: async () => '{}' }; } });
            window.MusicKit = {
              configure: async () => ({
                isAuthorized: true, isPlaying: false, playbackState: 0, currentPlaybackTime: 0,
                addEventListener() {}, removeEventListener() {},
                async setStationQueue(q) { stationCalls.push(q); this.isPlaying = true; this.playbackState = 2; this.currentPlaybackTime = 0.5; },
                async setQueue(q) { queueCalls.push(q); this.isPlaying = true; this.playbackState = 2; this.currentPlaybackTime = 0.5; },
                async play() { this.isPlaying = true; this.playbackState = 2; this.currentPlaybackTime = 0.5; }
              })
            };
            /*RUN*/
            (async () => {
              const cardPlay = await window.__exoMK.act('play', { text: 'am:song-station:99001' });
              const songStation = await window.__exoMK.act('station', { uri: 'am:songs:77701' });
              const artistStation = await window.__exoMK.act('station', { uri: 'am:artists:88801' });
              const liveStation = await window.__exoMK.act('play', { text: 'am:stations:ra.978194965' });
              return { cardPlay, songStation, artistStation, liveStation, stationCalls, queueCalls };
            })()
            """);

        Assert.True(modern.GetProperty("cardPlay").GetProperty("ok").GetBoolean());
        Assert.True(modern.GetProperty("songStation").GetProperty("ok").GetBoolean());
        Assert.True(modern.GetProperty("artistStation").GetProperty("ok").GetBoolean());
        Assert.True(modern.GetProperty("liveStation").GetProperty("ok").GetBoolean());
        var sCalls = modern.GetProperty("stationCalls").EnumerateArray().ToList();
        Assert.Equal(3, sCalls.Count);
        Assert.Equal("99001", sCalls[0].GetProperty("song").GetString());
        Assert.Equal("77701", sCalls[1].GetProperty("song").GetString());
        Assert.Equal("88801", sCalls[2].GetProperty("artist").GetString());
        var qCalls = modern.GetProperty("queueCalls").EnumerateArray().ToList();
        Assert.Single(qCalls);
        Assert.Equal("ra.978194965", qCalls[0].GetProperty("station").GetString());

        var legacy = await RunPageWithFakeMusicKitAsync("""
            const queueCalls = [];
            window.fetch = async () => ({ ok: true, status: 200, headers: { get: () => 'application/json' }, clone() { return { text: async () => '{}' }; } });
            window.MusicKit = {
              configure: async () => ({
                isAuthorized: true, isPlaying: false, playbackState: 0, currentPlaybackTime: 0,
                addEventListener() {}, removeEventListener() {},
                async setQueue(q) { queueCalls.push(q); this.isPlaying = true; this.playbackState = 2; this.currentPlaybackTime = 0.5; },
                async play() { this.isPlaying = true; this.playbackState = 2; this.currentPlaybackTime = 0.5; }
              })
            };
            /*RUN*/
            (async () => {
              const cardPlay = await window.__exoMK.act('play', { text: 'am:song-station:99001' });
              return { cardPlay, queueCalls };
            })()
            """);
        Assert.True(legacy.GetProperty("cardPlay").GetProperty("ok").GetBoolean());
        Assert.Equal("99001", legacy.GetProperty("queueCalls")[0].GetProperty("song").GetString());
        Assert.False(legacy.GetProperty("queueCalls")[0].TryGetProperty("station", out _));
    }

    [Fact]
    public async Task PlayItemsPlaysALibraryAlbumAndPlaylistFromTheClickedTrack()
    {
        var res = await RunPageWithFakeMusicKitAsync("""
            const queueCalls = [];
            const webPlayback = [];
            window.fetch = async (input, init) => {
              const url = typeof input === 'string' ? input : (input && (input.href || input.url)) || '';
              if (url.includes('webPlayback')) {
                webPlayback.push(JSON.parse(init.body));
                return { ok: true, status: 200, headers: { get: () => 'application/json' }, clone() { return { text: async () => '{"songList":[]}' }; } };
              }
              if (url.includes('/v1/me/library/songs/'))
                return { ok: false, status: 400, headers: { get: () => '' }, clone() { return { text: async () => '' }; } };
              return { ok: true, status: 200, headers: { get: () => 'application/json' }, clone() { return { text: async () => '{}' }; } };
            };
            let current = null;
            window.MusicKit = {
              configure: async () => ({
                isAuthorized: true, isPlaying: false, playbackState: 0, currentPlaybackTime: 0,
                addEventListener() {}, removeEventListener() {},
                async setQueue(q) {
                  queueCalls.push({ count: q.items.length, startWith: q.startWith, startPlaying: q.startPlaying, types: q.items.map(i => i.type), ids: q.items.map(i => i.id) });
                  current = q.items[q.startWith || 0];
                  if (q.startPlaying) await this.play();
                },
                async play() {
                  const pp = current.attributes.playParams;
                  await window.fetch('https://play.itunes.apple.com/WebObjects/MZPlay.woa/wa/webPlayback', {
                    method: 'POST', body: JSON.stringify({ universalLibraryId: pp.id }), headers: { Authorization: 'Bearer tok' }
                  });
                  this.isPlaying = true; this.playbackState = 2; this.currentPlaybackTime = 0.5;
                }
              })
            };
            /*RUN*/
            (async () => {
              const song = (id) => ({ id, type: 'library-songs', attributes: { name: id, playParams: { id, isLibrary: true, kind: 'song' } } });
              const album = await window.__exoMK.playItems([song('i.a1'), song('i.a2'), song('i.a3')], 1);
              const playlist = await window.__exoMK.playItems([song('i.p1'), song('i.p2')], 1);
              return { album, playlist, queueCalls, webPlayback };
            })()
            """);

        Assert.Equal(JsonValueKind.Object, res.GetProperty("album").ValueKind);
        Assert.True(res.GetProperty("album").GetProperty("ok").GetBoolean());
        Assert.Equal(JsonValueKind.Object, res.GetProperty("playlist").ValueKind);
        Assert.True(res.GetProperty("playlist").GetProperty("ok").GetBoolean());
        var calls = res.GetProperty("queueCalls").EnumerateArray().ToList();
        Assert.Equal(2, calls.Count);
        Assert.Equal(3, calls[0].GetProperty("count").GetInt32());
        Assert.Equal(1, calls[0].GetProperty("startWith").GetInt32());
        Assert.True(calls[0].GetProperty("startPlaying").GetBoolean());
        Assert.All(calls[0].GetProperty("types").EnumerateArray(), type => Assert.Equal("library-songs", type.GetString()));
        Assert.Equal(2, calls[1].GetProperty("count").GetInt32());
        Assert.Equal(1, calls[1].GetProperty("startWith").GetInt32());
        var payloads = res.GetProperty("webPlayback").EnumerateArray().ToList();
        Assert.Equal(2, payloads.Count);
        Assert.Equal("i.a2", payloads[0].GetProperty("universalLibraryId").GetString());
        Assert.Equal("i.p2", payloads[1].GetProperty("universalLibraryId").GetString());
    }

    private static async Task<JsonElement> RunPageRawAsync(string scenarioJs)
    {
        var node = FindNodeExecutable();
        Assert.NotNull(node);
        var runner = """
            const window = globalThis;
            window.localStorage = { getItem: () => null, setItem: () => {} };
            const document = { addEventListener: () => {} };
            globalThis.document = document;
            __SCENARIO_SETUP__
            __PAGE_SCRIPTS__
            (async () => {
              const res = await (__SCENARIO_RUN__);
              process.stdout.write(JSON.stringify(res));
            })().catch(e => {
              process.stderr.write(String(e && e.stack || e));
              process.exit(1);
            });
            """
            .Replace("__PAGE_SCRIPTS__", ExtractPageScripts(), StringComparison.Ordinal)
            .Replace("__SCENARIO_SETUP__", scenarioJs.Split("/*RUN*/")[0], StringComparison.Ordinal)
            .Replace("__SCENARIO_RUN__", scenarioJs.Split("/*RUN*/")[1], StringComparison.Ordinal);

        var psi = new System.Diagnostics.ProcessStartInfo(node!)
        {
            RedirectStandardInput = true,
            RedirectStandardOutput = true,
            RedirectStandardError = true,
            UseShellExecute = false,
            CreateNoWindow = true,
        };
        psi.ArgumentList.Add("-");
        using var proc = System.Diagnostics.Process.Start(psi)!;
        await proc.StandardInput.WriteAsync(runner);
        proc.StandardInput.Close();
        var stdout = await proc.StandardOutput.ReadToEndAsync();
        var stderr = await proc.StandardError.ReadToEndAsync();
        await proc.WaitForExitAsync(TestContext.Current.CancellationToken);
        Assert.True(proc.ExitCode == 0, "node failed: " + stderr);
        using var doc = JsonDocument.Parse(stdout);
        return doc.RootElement.Clone();
    }

    [Fact]
    public async Task ExecuteApplePlayAsyncSucceedsEndToEndAgainstRealPageForLibraryAndArtistPlayback()
    {
        var handler = new ApiScriptHandler(req =>
        {
            var pq = req.RequestUri!.PathAndQuery;
            if (pq.StartsWith("/v1/me/storefront", StringComparison.Ordinal))
            {
                return new HttpResponseMessage(HttpStatusCode.OK)
                {
                    Content = new StringContent("""{"data":[{"id":"us"}]}""", Encoding.UTF8, "application/json"),
                };
            }
            if (pq.StartsWith("/v1/me/library/songs?", StringComparison.Ordinal) && pq.Contains("limit=100"))
            {
                return new HttpResponseMessage(HttpStatusCode.OK)
                {
                    Content = new StringContent("""
                    {
                      "data": [
                        { "id": "i.first", "type": "library-songs", "attributes": { "name": "Alpha", "artistName": "One", "playParams": { "id": "i.first", "isLibrary": true, "kind": "song", "catalogId": "10001" } } },
                        { "id": "i.second", "type": "library-songs", "attributes": { "name": "Beta", "artistName": "Two", "playParams": { "id": "i.second", "isLibrary": true, "kind": "song", "catalogId": "10002" } } }
                      ],
                      "meta": { "total": 2 }
                    }
                    """, Encoding.UTF8, "application/json"),
                };
            }
            if (pq.StartsWith("/v1/me/library/albums/l.alb1/tracks?", StringComparison.Ordinal))
            {
                return new HttpResponseMessage(HttpStatusCode.OK)
                {
                    Content = new StringContent("""{"data":[{"id":"i.a1","type":"library-songs","attributes":{"name":"Track 1","playParams":{"id":"i.a1","isLibrary":true,"kind":"song","catalogId":"8001"}}}]}""", Encoding.UTF8, "application/json"),
                };
            }
            if (pq.StartsWith("/v1/me/library/playlists/p.mine/tracks?", StringComparison.Ordinal))
            {
                return new HttpResponseMessage(HttpStatusCode.OK)
                {
                    Content = new StringContent("""{"data":[{"id":"i.t1","type":"library-songs","attributes":{"name":"T1","playParams":{"id":"i.t1","isLibrary":true,"kind":"song","catalogId":"7001"}}},{"id":"i.t2","type":"library-songs","attributes":{"name":"T2","playParams":{"id":"i.t2","isLibrary":true,"kind":"song","catalogId":"7002"}}}]}""", Encoding.UTF8, "application/json"),
                };
            }
            if (pq.StartsWith("/v1/me/library/songs?", StringComparison.Ordinal) && pq.Contains("ids=i.solo"))
            {
                return new HttpResponseMessage(HttpStatusCode.OK)
                {
                    Content = new StringContent("""{"data":[{"id":"i.solo","type":"library-songs","attributes":{"name":"Solo","playParams":{"id":"i.solo","isLibrary":true,"kind":"song","catalogId":"55501"}}}]}""", Encoding.UTF8, "application/json"),
                };
            }
            if (pq.StartsWith("/v1/catalog/us/artists/9001?", StringComparison.Ordinal))
            {
                return new HttpResponseMessage(HttpStatusCode.OK)
                {
                    Content = new StringContent("""
                    {
                      "data": [
                        {
                          "id": "9001",
                          "type": "artists",
                          "attributes": { "name": "Artist One" },
                          "views": {
                            "top-songs": {
                              "data": [
                                { "id": "50001", "type": "songs", "attributes": { "name": "Top Hit", "artistName": "Artist One", "durationInMillis": 180000, "playParams": { "id": "50001", "kind": "song" } } }
                              ]
                            }
                          }
                        }
                      ]
                    }
                    """, Encoding.UTF8, "application/json"),
                };
            }
            return new HttpResponseMessage(HttpStatusCode.NotFound);
        });
        using var http = ExoHttp.Create(TimeSpan.FromSeconds(5), handler);
        using var client = new AppleMusicApiClient(() => Task.FromResult<string?>("dev.tok.sig"), () => "user_token_valid_1234567890", http);

        const string fakePlayerSetup = """
            window.fetch = async () => ({ ok: true, status: 200, headers: { get: () => 'application/json' }, clone() { return { text: async () => '{}' }; } });
            window.MusicKit = {
              configure: async () => ({
                isAuthorized: true, isPlaying: false, playbackState: 0, currentPlaybackTime: 0,
                addEventListener() {}, removeEventListener() {},
                async setQueue(q) { if (q.startPlaying) await this.play(); },
                async play() { this.isPlaying = true; this.playbackState = 2; this.currentPlaybackTime = 0.5; }
              })
            };
            """;

        var replies = new List<JsonElement>();
        async Task<JsonElement?> CallRealPage(string expr, bool _)
        {
            var reply = await RunPageWithFakeMusicKitAsync(fakePlayerSetup + "\n/*RUN*/\n" + expr);
            replies.Add(reply);
            return reply;
        }

        var libSong = await MusicEngineService.ExecuteApplePlayAsync(client, CallRealPage, "play", "am:library-songs:i.second", "am:library-songs:all", 1, null, null, "title|", TestContext.Current.CancellationToken);
        var libAlbum = await MusicEngineService.ExecuteApplePlayAsync(client, CallRealPage, "play", null, "am:library-albums:l.alb1", null, null, null, null, TestContext.Current.CancellationToken);
        var libPlaylist = await MusicEngineService.ExecuteApplePlayAsync(client, CallRealPage, "play", "am:library-songs:i.t2", "am:library-playlists:p.mine", 1, null, null, null, TestContext.Current.CancellationToken);
        var soloSong = await MusicEngineService.ExecuteApplePlayAsync(client, CallRealPage, "play", "am:library-songs:i.solo", null, null, null, null, null, TestContext.Current.CancellationToken);
        var artistTop = await MusicEngineService.ExecuteApplePlayAsync(client, CallRealPage, "play", "am:songs:50001", "am:artists:9001", 0, null, null, null, TestContext.Current.CancellationToken);

        Assert.True(libSong.Ok, libSong.Message);
        Assert.True(libAlbum.Ok, libAlbum.Message);
        Assert.True(libPlaylist.Ok, libPlaylist.Message);
        Assert.True(soloSong.Ok, soloSong.Message);
        Assert.True(artistTop.Ok, artistTop.Message);
        var gone = await MusicEngineService.ExecuteApplePlayAsync(client, CallRealPage, "play", "am:songs:59999", "am:artists:9001", 0, null, null, null, TestContext.Current.CancellationToken);
        Assert.False(gone.Ok);
        Assert.False(string.IsNullOrWhiteSpace(gone.Message));
        Assert.Equal(5, replies.Count);
        Assert.All(replies, r =>
        {
            Assert.Equal(JsonValueKind.Object, r.ValueKind);
            Assert.True(r.GetProperty("ok").GetBoolean());
        });

        var unconfigured = await RunPageRawAsync("""
            window.fetch = async () => ({ ok: true, status: 200, headers: { get: () => 'application/json' }, clone() { return { text: async () => '{}' }; } });
            /*RUN*/
            (async () => {
              const songsErr = await window.__exoMK.playSongs(['50001'], 0);
              const itemsErr = await window.__exoMK.playItems([{ id: 'i.first', type: 'library-songs' }], 0);
              return { songsErr, itemsErr };
            })()
            """);
        Assert.False(unconfigured.GetProperty("songsErr").GetProperty("ok").GetBoolean());
        Assert.Contains("not configured", unconfigured.GetProperty("songsErr").GetProperty("error").GetString());
        Assert.False(unconfigured.GetProperty("itemsErr").GetProperty("ok").GetBoolean());
        Assert.Contains("not configured", unconfigured.GetProperty("itemsErr").GetProperty("error").GetString());
    }

    [Fact]
    public async Task WebPlaybackAndLicenseFailuresRouteThroughRealPageAndHostFallback()
    {
        var handler = new ApiScriptHandler(req =>
        {
            var pq = req.RequestUri!.PathAndQuery;
            if (pq.StartsWith("/v1/me/library/songs?", StringComparison.Ordinal) && pq.Contains("limit=100"))
            {
                return new HttpResponseMessage(HttpStatusCode.OK)
                {
                    Content = new StringContent("""
                    {
                      "data": [
                        { "id": "i.first", "type": "library-songs", "attributes": { "name": "Alpha", "artistName": "One", "playParams": { "id": "i.first", "isLibrary": true, "kind": "song", "catalogId": "10001" } } },
                        { "id": "i.uploaded", "type": "library-songs", "attributes": { "name": "Gamma Upload", "artistName": "Local", "playParams": { "id": "i.uploaded", "isLibrary": true, "kind": "song" } } }
                      ],
                      "meta": { "total": 2 }
                    }
                    """, Encoding.UTF8, "application/json"),
                };
            }
            if (pq.StartsWith("/v1/me/library/playlists/p.mine/tracks?", StringComparison.Ordinal))
            {
                return new HttpResponseMessage(HttpStatusCode.OK)
                {
                    Content = new StringContent("""
                    {
                      "data": [
                        { "id": "i.t1", "type": "library-songs", "attributes": { "name": "T1", "playParams": { "id": "i.t1", "isLibrary": true, "kind": "song", "catalogId": "7001" } } },
                        { "id": "i.t2", "type": "library-songs", "attributes": { "name": "T2", "playParams": { "id": "i.t2", "isLibrary": true, "kind": "song", "catalogId": "7002" } } }
                      ]
                    }
                    """, Encoding.UTF8, "application/json"),
                };
            }
            if (pq.StartsWith("/v1/me/library/albums/l.alb1/tracks?", StringComparison.Ordinal))
            {
                return new HttpResponseMessage(HttpStatusCode.OK)
                {
                    Content = new StringContent("""
                    {
                      "data": [
                        { "id": "i.up0", "type": "library-songs", "attributes": { "name": "Uploaded Intro", "playParams": { "id": "i.up0", "isLibrary": true, "kind": "song" } } },
                        { "id": "i.a1", "type": "library-songs", "attributes": { "name": "Track 1", "playParams": { "id": "i.a1", "isLibrary": true, "kind": "song", "catalogId": "8001" } } }
                      ]
                    }
                    """, Encoding.UTF8, "application/json"),
                };
            }
            return new HttpResponseMessage(HttpStatusCode.NotFound);
        });
        using var http = ExoHttp.Create(TimeSpan.FromSeconds(5), handler);
        using var client = new AppleMusicApiClient(() => Task.FromResult<string?>("dev.tok.sig"), () => "user_token_valid_1234567890", http);

        const string license403Setup = """
            window.fetch = async (input) => {
              const url = typeof input === 'string' ? input : (input && (input.href || input.url)) || '';
              if (url.includes('acquireWebPlaybackLicense')) {
                return { ok: false, status: 403, headers: { get: () => 'application/json' }, clone() { return { text: async () => '{"failureType":"license"}' }; } };
              }
              return { ok: true, status: 200, headers: { get: () => 'application/json' }, clone() { return { text: async () => '{}' }; } };
            };
            window.MusicKit = {
              configure: async () => ({
                isAuthorized: true, isPlaying: false, playbackState: 0, currentPlaybackTime: 0,
                addEventListener() {}, removeEventListener() {},
                async setQueue(q) { if (q.startPlaying) await this.play(); },
                async play() {
                  const r = await window.fetch('https://play.itunes.apple.com/WebObjects/MZPlay.woa/wa/acquireWebPlaybackLicense', { method: 'POST' });
                  if (!r.ok) throw new Error('playback failed');
                }
              })
            };
            """;
        var licenseReplies = new List<JsonElement>();
        var licenseRes = await MusicEngineService.ExecuteApplePlayAsync(
            client,
            async (expr, _) =>
            {
                var reply = await RunPageWithFakeMusicKitAsync(license403Setup + "\n/*RUN*/\n" + expr);
                licenseReplies.Add(reply);
                return reply;
            },
            "play", "am:library-songs:i.first", "am:library-songs:all", 0, null, null, "title|", TestContext.Current.CancellationToken);
        Assert.False(licenseRes.Ok);
        Assert.Contains("DRM license", licenseRes.Message);
        Assert.Single(licenseReplies);
        Assert.Equal("license", licenseReplies[0].GetProperty("reason").GetString());
        Assert.False(licenseReplies[0].GetProperty("libraryFetchFailed").GetBoolean());
        Assert.Equal(403, licenseReplies[0].GetProperty("httpStatus").GetInt32());

        const string webPlayback404ForItemsSetup = """
            window.fetch = async (input) => {
              const url = typeof input === 'string' ? input : (input && (input.href || input.url)) || '';
              if (url.includes('webPlayback')) {
                return { ok: false, status: 404, headers: { get: () => 'application/json' }, clone() { return { text: async () => '{"failureType":"not_found"}' }; } };
              }
              return { ok: true, status: 200, headers: { get: () => 'application/json' }, clone() { return { text: async () => '{}' }; } };
            };
            let currentIsItems = false;
            window.MusicKit = {
              configure: async () => ({
                isAuthorized: true, isPlaying: false, playbackState: 0, currentPlaybackTime: 0,
                addEventListener() {}, removeEventListener() {},
                async setQueue(q) {
                  currentIsItems = Array.isArray(q.items);
                  if (q.startPlaying) await this.play();
                },
                async play() {
                  if (currentIsItems) {
                    const r = await window.fetch('https://play.itunes.apple.com/WebObjects/MZPlay.woa/wa/webPlayback', { method: 'POST' });
                    if (!r.ok) throw new Error('webPlayback rejected');
                  }
                  this.isPlaying = true; this.playbackState = 2; this.currentPlaybackTime = 0.5;
                }
              })
            };
            """;

        var plExprs = new List<string>();
        var plReplies = new List<JsonElement>();
        var plRes = await MusicEngineService.ExecuteApplePlayAsync(
            client,
            async (expr, _) =>
            {
                plExprs.Add(expr);
                var reply = await RunPageWithFakeMusicKitAsync(webPlayback404ForItemsSetup + "\n/*RUN*/\n" + expr);
                plReplies.Add(reply);
                return reply;
            },
            "play", "am:library-songs:i.t2", "am:library-playlists:p.mine", 1, null, null, null, TestContext.Current.CancellationToken);
        Assert.True(plRes.Ok, plRes.Message);
        Assert.Equal(2, plExprs.Count);
        Assert.Contains("playItems(", plExprs[0]);
        Assert.Contains("""playSongs(["7001","7002"],1)""", plExprs[1]);
        Assert.False(plReplies[0].GetProperty("ok").GetBoolean());
        Assert.True(plReplies[0].GetProperty("libraryFetchFailed").GetBoolean());
        Assert.Equal("library", plReplies[0].GetProperty("reason").GetString());
        Assert.Equal(404, plReplies[0].GetProperty("httpStatus").GetInt32());
        Assert.True(plReplies[1].GetProperty("ok").GetBoolean());

        var uploaded404Replies = new List<JsonElement>();
        var uploaded404Res = await MusicEngineService.ExecuteApplePlayAsync(
            client,
            async (expr, _) =>
            {
                var reply = await RunPageWithFakeMusicKitAsync(webPlayback404ForItemsSetup + "\n/*RUN*/\n" + expr);
                uploaded404Replies.Add(reply);
                return reply;
            },
            "play", "am:library-songs:i.uploaded", "am:library-songs:all", 1, null, null, "title|", TestContext.Current.CancellationToken);
        Assert.False(uploaded404Res.Ok);
        Assert.Contains("Gamma Upload", uploaded404Res.Message);
        Assert.Contains("uploaded or matched", uploaded404Res.Message);
        Assert.Single(uploaded404Replies);
        Assert.True(uploaded404Replies[0].GetProperty("libraryFetchFailed").GetBoolean());
        Assert.Equal("library", uploaded404Replies[0].GetProperty("reason").GetString());

        const string unsupportedSetup = """
            window.fetch = async (input) => {
              const url = typeof input === 'string' ? input : (input && (input.href || input.url)) || '';
              if (url.includes('webPlayback')) {
                return { ok: true, status: 200, headers: { get: () => 'application/json' }, clone() { return { text: async () => '{"songList":[]}' }; } };
              }
              return { ok: true, status: 200, headers: { get: () => 'application/json' }, clone() { return { text: async () => '{}' }; } };
            };
            window.MusicKit = {
              configure: async () => ({
                isAuthorized: true, isPlaying: false, playbackState: 0, currentPlaybackTime: 0,
                addEventListener() {}, removeEventListener() {},
                async setQueue(q) { if (q.startPlaying) await this.play(); },
                async play() {
                  await window.fetch('https://play.itunes.apple.com/WebObjects/MZPlay.woa/wa/webPlayback', { method: 'POST' });
                  const err = new Error('No playable assets returned');
                  err.errorCode = 'UNSUPPORTED_ERROR';
                  throw err;
                }
              })
            };
            """;
        var unsupportedReplies = new List<JsonElement>();
        var unsupportedRes = await MusicEngineService.ExecuteApplePlayAsync(
            client,
            async (expr, _) =>
            {
                var reply = await RunPageWithFakeMusicKitAsync(unsupportedSetup + "\n/*RUN*/\n" + expr);
                unsupportedReplies.Add(reply);
                return reply;
            },
            "play", "am:library-songs:i.uploaded", "am:library-songs:all", 1, null, null, "title|", TestContext.Current.CancellationToken);
        Assert.False(unsupportedRes.Ok);
        Assert.Contains("Gamma Upload", unsupportedRes.Message);
        Assert.Contains("uploaded or matched", unsupportedRes.Message);
        Assert.Single(unsupportedReplies);
        Assert.True(unsupportedReplies[0].GetProperty("libraryFetchFailed").GetBoolean());
        Assert.Equal("library", unsupportedReplies[0].GetProperty("reason").GetString());

        var albumSkipExprs = new List<string>();
        var albumSkipRes = await MusicEngineService.ExecuteApplePlayAsync(
            client,
            async (expr, _) =>
            {
                albumSkipExprs.Add(expr);
                return await RunPageWithFakeMusicKitAsync(webPlayback404ForItemsSetup + "\n/*RUN*/\n" + expr);
            },
            "play", null, "am:library-albums:l.alb1", null, null, null, null, TestContext.Current.CancellationToken);
        Assert.True(albumSkipRes.Ok, albumSkipRes.Message);
        Assert.Equal(2, albumSkipExprs.Count);
        Assert.Contains("playItems(", albumSkipExprs[0]);
        Assert.Contains("""playSongs(["8001"],0)""", albumSkipExprs[1]);

        const string webPlayback403AuthSetup = """
            window.fetch = async (input) => {
              const url = typeof input === 'string' ? input : (input && (input.href || input.url)) || '';
              if (url.includes('webPlayback')) {
                return { ok: false, status: 403, headers: { get: () => 'application/json' }, clone() { return { text: async () => '{"failureType":"40300"}' }; } };
              }
              return { ok: true, status: 200, headers: { get: () => 'application/json' }, clone() { return { text: async () => '{}' }; } };
            };
            window.MusicKit = {
              configure: async () => ({
                isAuthorized: true, isPlaying: false, playbackState: 0, currentPlaybackTime: 0,
                addEventListener() {}, removeEventListener() {},
                async setQueue(q) { if (q.startPlaying) await this.play(); },
                async play() {
                  const r = await window.fetch('https://play.itunes.apple.com/WebObjects/MZPlay.woa/wa/webPlayback', { method: 'POST' });
                  if (!r.ok) throw new Error('webPlayback forbidden');
                }
              })
            };
            """;
        var authReplies = new List<JsonElement>();
        var authRes = await MusicEngineService.ExecuteApplePlayAsync(
            client,
            async (expr, _) =>
            {
                var reply = await RunPageWithFakeMusicKitAsync(webPlayback403AuthSetup + "\n/*RUN*/\n" + expr);
                authReplies.Add(reply);
                return reply;
            },
            "play", "am:library-songs:i.uploaded", "am:library-songs:all", 1, null, null, "title|", TestContext.Current.CancellationToken);
        Assert.False(authRes.Ok);
        Assert.Contains("Sign in", authRes.Message);
        Assert.Single(authReplies);
        Assert.Equal("auth", authReplies[0].GetProperty("reason").GetString());
        Assert.False(authReplies[0].GetProperty("libraryFetchFailed").GetBoolean());
    }
}