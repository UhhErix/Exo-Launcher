using System.Text.Json;

namespace ExoLauncher.Helpers;

internal static class AppleMusicPage
{
    internal const string VirtualHost = "music.exo.local";

    internal const string PageUri = "https://music.exo.local/index.html";

    private const string FolderName = "apple-music-page";
    private const string FileName = "index.html";

    internal static string EnsurePageFolder()
    {
        var folder = Path.Combine(PathHelper.AppDataDir, FolderName);
        Directory.CreateDirectory(folder);
        var path = Path.Combine(folder, FileName);
        var existing = File.Exists(path) ? File.ReadAllText(path) : null;
        if (!string.Equals(existing, PageHtml, StringComparison.Ordinal))
            AtomicFile.WriteAllText(path, PageHtml);
        return folder;
    }

    internal static string Configure(string developerToken) =>
        "window.__exoMK&&window.__exoMK.configure(" + JsonSerializer.Serialize(developerToken) + ")";

    internal static string Authorize() => "window.__exoMK&&window.__exoMK.authorize()";

    internal static string CancelAuthorize() => "window.__exoMK&&window.__exoMK.cancelAuthorize()";

    internal static string Status() => "window.__exoMK&&window.__exoMK.status()";

    internal static string UserToken() => "window.__exoMK&&window.__exoMK.userToken()";

    internal static bool RotationShouldReload(bool playing, bool hasItem, bool startsPlayback, DateTimeOffset pageTokenExpiresAt, DateTimeOffset now)
    {
        if (playing) return false;
        if (!hasItem) return true;
        return startsPlayback && now >= pageTokenExpiresAt;
    }

    internal static string View(string view, string? uri, string? query, int offset)
    {
        var args = JsonSerializer.Serialize(view) + "," +
            JsonSerializer.Serialize(new { uri, text = query, number = offset });
        return "window.__exoMK&&window.__exoMK.view(" + args + ")";
    }

    internal static string Act(string action, string? uri, string? context, int? index, bool? on, string? uid)
    {
        var args = JsonSerializer.Serialize(action) + "," +
            JsonSerializer.Serialize(new { uri, text = context, number = index ?? -1, on, uid });
        return "window.__exoMK&&window.__exoMK.act(" + args + ")";
    }

    internal static string PlaySongs(IReadOnlyList<string> ids, int startWith) =>
        "window.__exoMK&&window.__exoMK.playSongs(" + JsonSerializer.Serialize(ids) + "," + startWith + ")";

    internal static string PlayItems(IReadOnlyList<Dictionary<string, object?>> items, int startWith) =>
        "window.__exoMK&&window.__exoMK.playItems(" + JsonSerializer.Serialize(items) + "," + startWith + ")";

    internal const string PageHtml = """
        <!doctype html>
        <html lang="en">
        <head>
        <meta charset="utf-8">
        <title>Exo Apple Music</title>
        <link rel="preconnect" href="https://api.music.apple.com" crossorigin>
        <script>
        window.__exoMKFetchDiag = (function () {
          var last = null, pending = null, activeToken = '', rotates = false;
          function urlOf(input) {
            if (typeof input === 'string') return input;
            if (input && typeof input.href === 'string') return input.href;
            if (input && typeof input.url === 'string') return input.url;
            return '';
          }
          function parseUrl(u) {
            try { return new URL(String(u || '')); } catch (_) { return null; }
          }
          function isAppleHost(parsed) {
            if (!parsed || parsed.protocol !== 'https:') return false;
            var h = parsed.hostname.toLowerCase();
            return h === 'apple.com' || h.slice(-10) === '.apple.com';
          }
          function classifyHost(parsed) {
            if (!isAppleHost(parsed)) return '';
            var h = parsed.hostname.toLowerCase();
            if (h === 'api.music.apple.com') return 'api';
            if (h === 'play.itunes.apple.com' || h === 'buy.itunes.apple.com') return 'play';
            if (/\/(license|webplayback|renewmusictoken|acquirewebplaybacklicense)/i.test(parsed.pathname)) return 'play';
            return '';
          }
          function safeUrl(u) {
            var parsed = parseUrl(u);
            if (!parsed) return String(u || '').slice(0, 180);
            var isSearch = parsed.pathname.toLowerCase().indexOf('/search') >= 0;
            var parts = [];
            try {
              parsed.searchParams.forEach(function (val, key) {
                var sensitive = isSearch || /(token|auth|key|sig|secret|term|^q$|^a$)/i.test(key) || String(val).length > 64;
                parts.push(sensitive ? key : (key + '=' + val));
              });
            } catch (_) {}
            var q = parts.length ? ('?' + parts.join('&')) : '';
            return (parsed.origin + parsed.pathname + (q.length > 96 ? q.slice(0, 96) + '...' : q)).slice(0, 180);
          }
          function sanitize(text) {
            return String(text || '')
              .replace(/Bearer\s+[A-Za-z0-9._~+/-]+=*/gi, 'Bearer [redacted]')
              .replace(/[A-Za-z0-9_-]{24,}\.[A-Za-z0-9_-]{24,}\.[A-Za-z0-9_-]{24,}/g, '[redacted]')
              .replace(/[A-Za-z0-9_+/-]{80,}={0,2}/g, '[redacted]')
              .replace(/\s+/g, ' ')
              .trim()
              .slice(0, 220);
          }
          function readAuth(headers) {
            if (!headers) return '';
            if (typeof headers.get === 'function') return String(headers.get('authorization') || '');
            if (Array.isArray(headers)) {
              for (var i = 0; i < headers.length; i++) {
                if (headers[i] && String(headers[i][0] || '').toLowerCase() === 'authorization') return String(headers[i][1] || '');
              }
              return '';
            }
            for (var k in headers) {
              if (Object.prototype.hasOwnProperty.call(headers, k) && k.toLowerCase() === 'authorization') return String(headers[k] || '');
            }
            return '';
          }
          function replaceAuth(headers, token) {
            var nextVal = 'Bearer ' + token;
            if (typeof Headers === 'function') {
              try {
                var h = new Headers(headers);
                h.set('Authorization', nextVal);
                return h;
              } catch (_) {}
            }
            if (Array.isArray(headers)) {
              var arr = [], replaced = false;
              for (var i = 0; i < headers.length; i++) {
                var pair = headers[i];
                if (pair && String(pair[0] || '').toLowerCase() === 'authorization') {
                  if (!replaced) { arr.push(['Authorization', nextVal]); replaced = true; }
                } else arr.push(pair);
              }
              if (!replaced) arr.push(['Authorization', nextVal]);
              return arr;
            }
            var copy = {};
            if (headers && typeof headers.forEach === 'function') {
              headers.forEach(function (v, k) { copy[k.toLowerCase() === 'authorization' ? 'Authorization' : k] = v; });
            } else if (headers) {
              for (var k in headers) {
                if (Object.prototype.hasOwnProperty.call(headers, k) && k.toLowerCase() !== 'authorization') copy[k] = headers[k];
              }
            }
            copy.Authorization = nextVal;
            return copy;
          }
          function rewriteAuth(input, init, parsed) {
            if (!activeToken || !isAppleHost(parsed)) return init;
            var hasInitHeaders = !!(init && init.headers);
            var srcHeaders = hasInitHeaders ? init.headers : (input && input.headers) || null;
            var current = readAuth(srcHeaders);
            if (!/^Bearer\s+/i.test(current)) return init;
            if (current === 'Bearer ' + activeToken) return init;
            var nextInit = Object.assign({}, init || {});
            nextInit.headers = replaceAuth(srcHeaders, activeToken);
            return nextInit;
          }
          function readBoundedBody(res) {
            if (res && res.body && typeof res.body.getReader === 'function') {
              var reader = res.body.getReader(), chunks = [], total = 0;
              function pump() {
                return reader.read().then(function (step) {
                  if (step && step.value) {
                    chunks.push(step.value);
                    total += step.value.length || step.value.byteLength || 0;
                  }
                  if (!step || step.done || total >= 4096) {
                    try { reader.cancel(); } catch (_) {}
                    if (typeof TextDecoder === 'function') {
                      var dec = new TextDecoder(), out = '';
                      for (var i = 0; i < chunks.length; i++) out += dec.decode(chunks[i], { stream: i + 1 < chunks.length });
                      return out;
                    }
                    return chunks.map(String).join('');
                  }
                  return pump();
                });
              }
              return pump();
            }
            return res.text();
          }
          if (typeof window.fetch === 'function') {
            var origFetch = window.fetch.bind(window);
            rotates = true;
            window.fetch = function (input, init) {
              var url = urlOf(input);
              var parsed = parseUrl(url);
              var callInit = rewriteAuth(input, init, parsed);
              var kind = classifyHost(parsed);
              if (!kind) return origFetch(input, callInit);
              var isJsonPlay = kind === 'play' && /\/(license|webplayback|renewmusictoken|acquirewebplaybacklicense)/i.test(parsed.pathname);
              return origFetch(input, callInit).then(function (res) {
                var ct = '';
                try { ct = (res.headers && res.headers.get && res.headers.get('content-type')) || ''; } catch (_) {}
                var nonJson = ct.toLowerCase().indexOf('json') < 0;
                var suspicious = !res.ok || (kind === 'api' ? (res.status === 204 || nonJson) : (isJsonPlay && nonJson));
                if (suspicious) {
                  var entry = { status: res.status | 0, ct: ct.slice(0, 60), url: safeUrl(url), body: '' };
                  last = entry;
                  try {
                    if (typeof res.clone === 'function') {
                      pending = readBoundedBody(res.clone()).then(function (t) {
                        entry.body = sanitize(t);
                      }, function () {});
                    }
                  } catch (_) {}
                }
                return res;
              }, function (err) {
                last = { status: 0, ct: '', url: safeUrl(url), body: sanitize(err && err.message || err) };
                throw err;
              });
            };
          }
          return {
            rotates: rotates,
            setToken: function (t) { activeToken = typeof t === 'string' ? t : ''; },
            token: function () { return activeToken; },
            clear: function () { last = null; pending = null; },
            last: function () { return last; },
            settle: function () {
              if (!pending) return Promise.resolve();
              return Promise.race([pending, new Promise(function (r) { setTimeout(r, 120); })]);
            }
          };
        })();
        </script>
        <script src="https://js-cdn.music.apple.com/musickit/v3/musickit.js"></script>
        </head>
        <body>
        <p>Exo's Apple Music player. Nothing is shown here; Exo's Music room is the player.</p>
        <script>
        window.__exoMK = (function () {
          var instance = null, configuredFor = null, authorizing = null;
          var fetchDiag = window.__exoMKFetchDiag || { clear: function () {}, last: function () { return null; }, settle: function () { return Promise.resolve(); } };
          var ready = new Promise(function (resolve) {
            if (window.MusicKit && typeof MusicKit.configure === 'function') resolve();
            else document.addEventListener('musickitloaded', function () { resolve(); }, { once: true });
          });
          function mk() {
            if (!instance) throw new Error('MusicKit is not configured');
            return instance;
          }
          function configure(token) {
            return ready.then(function () {
              if (typeof fetchDiag.setToken === 'function') fetchDiag.setToken(token);
              if (instance) {
                if (configuredFor === token) return true;
                if (fetchDiag.rotates) {
                  configuredFor = token;
                  return true;
                }
                return 'reload';
              }
              return Promise.resolve(MusicKit.configure({ developerToken: token, app: { name: 'Exo Launcher', build: '1' } })).then(function (configured) {
                instance = configured && (typeof configured.play === 'function' || typeof configured.setQueue === 'function')
                  ? configured
                  : (typeof MusicKit.getInstance === 'function' ? MusicKit.getInstance() : configured);
                configuredFor = token;
                try { var kept = +localStorage.getItem('exo.bitrate'); if (kept === 64 || kept === 256) instance.bitrate = kept; } catch (_) {}
                return true;
              });
            });
          }
          function authorize() {
            if (authorizing) return authorizing;
            var p = ready.then(function () {
              var m = mk();
              if (!m.isAuthorized) return m.authorize();
              var again = function () { return m.authorize(); };
              return Promise.resolve(typeof m.unauthorize === 'function' ? m.unauthorize() : null).then(again, again);
            });
            authorizing = p.then(function (v) { authorizing = null; return v; }, function (e) { authorizing = null; throw e; });
            return authorizing;
          }
          function cancelAuthorize() { authorizing = null; return true; }
          function parse(u) {
            var m = /^am:([a-z-]+):(.+)$/.exec(u || '');
            return m ? { type: m[1], id: m[2], library: m[1].indexOf('library-') === 0 } : null;
          }
          function s(v, n) { return typeof v === 'string' ? v.slice(0, n || 300) : ''; }
          function art(a, size) {
            var url = a && a.url || (typeof a === 'string' ? a : '');
            // Whole or not at all: a cut URL is a 404 (mosaic station art runs past 600 characters).
            if (typeof url !== 'string' || !url || url.length > 2048) return '';
            size = size || 240;
            url = url.replace('{w}', size).replace('{h}', size).replace('{c}', 'bb').replace('{f}', 'jpg');
            return url.indexOf('https://') === 0 ? url : '';
          }
          function link(v) { v = s(v, 400); return v.indexOf('https://music.apple.com/') === 0 ? v : ''; }
          function apiStatus(r) {
            if (!r) return 0;
            var body = r.response && r.response.data || r.data || r;
            var first = body.errors && body.errors[0];
            var code = Number(first && first.status || r.response && r.response.status || r.status || r.statusCode);
            return Number.isInteger(code) && code >= 100 && code < 600 ? code : 0;
          }
          async function api(path, params) {
            var r = await mk().api.music(path, params || {});
            var body = r && (r.data || r.json) || r || {};
            var status = apiStatus(r);
            if (status >= 400 || body.errors && body.errors.length) throw { status: status };
            var data = Array.isArray(body) ? body : body.data;
            return { item: data && data[0], status: status };
          }
          function signedIn() { try { return !!mk().isAuthorized; } catch (_) { return false; } }
          function queueTrack(it) {
            if (!it) return null;
            var a = it.attributes || {}, type = it.type === 'song' || !it.type ? (/^i\./.test(it.id) ? 'library-songs' : 'songs') : it.type;
            if (type === 'librarySong' || type === 'library-song') type = 'library-songs';
            if (type === 'musicVideo') type = 'music-videos';
            var artURL = it.artworkURL || a.artwork && a.artwork.url || '';
            return { uri: 'am:' + type + ':' + s(String(it.id), 160), uid: '', title: s(it.title || a.name, 200),
              artists: (it.artistName || a.artistName) ? [{ uri: '', name: s(it.artistName || a.artistName, 120) }] : [],
              album: null, image: art(artURL), durationMs: +it.playbackDuration || +a.durationInMillis || 0,
              explicit: a.contentRating === 'explicit', playable: it.isPlayable !== false, url: link(a.url) };
          }
          function queueItems() { var q = mk().queue; return q && q.items || []; }
          function nowIndex(m) { var i = m.nowPlayingItemIndex; return typeof i === 'number' && i >= 0 ? i : m.queue && m.queue.position || 0; }
          var toRoom = { 0: 0, 1: 2, 2: 1 }, toKit = { 0: 0, 1: 2, 2: 1 };
          var storefront = 'us';
          function lyricTime(v) {
            v = String(v || '').trim();
            if (!v) return NaN;
            if (/ms$/.test(v)) return parseFloat(v);
            if (/s$/.test(v)) return parseFloat(v) * 1000;
            var parts = v.split(':').map(parseFloat), t = 0;
            for (var i = 0; i < parts.length; i++) t = t * 60 + parts[i];
            return t * 1000;
          }
          function words(p) {
            var out = [];
            (function walk(n, bg) {
              [].forEach.call(n.childNodes, function (c) {
                if (c.nodeType === 3) { if (out.length) out[out.length - 1].text += c.textContent; return; }
                if (c.nodeType !== 1) return;
                var inBg = bg || c.getAttribute('ttm:role') === 'x-bg';
                var b = c.getAttribute('begin');
                if (b && !c.querySelector('[begin]')) out.push({ start: Math.round(lyricTime(b)), end: Math.round(lyricTime(c.getAttribute('end'))), text: c.textContent || '', bg: inBg });
                else walk(c, inBg);
              });
            })(p, false);
            return out.length > 1 && out.length < 120 && out.every(function (x) { return isFinite(x.start) && isFinite(x.end); })
              ? out.map(function (x) { var w = { start: x.start, end: x.end, text: s(x.text.replace(/\s+/g, ' '), 80) }; if (x.bg) w.bg = true; return w; }) : null;
          }
          function ttmlLines(ttml) {
            var doc = new DOMParser().parseFromString(String(ttml), 'application/xml');
            var root = doc.documentElement, timing = root && (root.getAttribute('itunes:timing') || '');
            var nodes = doc.getElementsByTagNameNS ? doc.getElementsByTagNameNS('*', 'p') : doc.getElementsByTagName('p');
            var ps = [].slice.call(nodes, 0, 400);
            var lines = ps.map(function (n) {
              return { start: lyricTime(n.getAttribute('begin')), text: s((n.textContent || '').replace(/\s+/g, ' ').trim(), 300), words: timing === 'Word' ? words(n) : null,
                agent: s(n.getAttribute('ttm:agent') || '', 12) };
            });
            lines = lines.filter(function (l) { return l.text; });
            var synced = timing !== 'None' && lines.length > 0 && lines.every(function (l) { return isFinite(l.start); });
            return { synced: synced, lines: lines.map(function (l) {
              var line = { start: synced ? Math.max(0, Math.round(l.start)) : 0, text: l.text };
              if (synced && l.words) line.words = l.words;
              if (l.agent) line.agent = l.agent;
              return line;
            }) };
          }
          async function lyricSongId(p) {
            if (!p.library && /^\d+$/.test(p.id)) return p.id;
            function catalogId(item) {
              if (!item) return '';
              var rel = item.relationships && item.relationships.catalog && item.relationships.catalog.data;
              var attrs = item.attributes && item.attributes.playParams;
              var pp = item.playParams;
              var ids = [rel && rel[0] && rel[0].id, pp && pp.catalogId, attrs && attrs.catalogId, item.catalogId];
              var id = ids.find(function (v) { return v && /^\d+$/.test(v); });
              return id ? String(id) : '';
            }
            var now = mk().nowPlayingItem;
            var id = now && String(now.id) === p.id && catalogId(now);
            if (id) return id;
            if (!p.library && !/^i\./.test(p.id)) return '';
            var song = await api('/v1/me/library/songs/' + encodeURIComponent(p.id), { include: 'catalog' });
            return catalogId(song.item);
          }
          var views = {
            queue: function () {
              var m = mk(), items = queueItems(), i = nowIndex(m);
              var current = queueTrack(items[i]), queued = [], auto = [];
              for (var k = i + 1; k < items.length && queued.length + auto.length < 100; k++) {
                var t = queueTrack(items[k]);
                if (!t) continue;
                t.uid = String(k);
                (items[k].isAutoplay ? auto : queued).push(t);
              }
              return { current: current, queued: queued, next: [], autoplayed: auto, autoplay: !!m.autoplayEnabled };
            },
            player: function () {
              var m = mk(), now = m.nowPlayingItem, t = queueTrack(now);
              return { trackUri: t ? t.uri : '', contextUri: '', shuffle: m.shuffleMode === 1, repeat: toRoom[m.repeatMode] || 0, liked: false,
                canShuffle: !!t, canRepeat: !!t, image: t ? art(now.artworkURL || '', 1040) : '', title: t ? t.title : '', artists: t ? t.artists : [],
                autoplay: !!m.autoplayEnabled };
            },
            lyricSong: function (a) {
              var now = mk().nowPlayingItem, t = queueTrack(now);
              if (!t || t.uri !== a.uri || !/^am:(library-)?songs:/.test(t.uri)) return {};
              var attrs = now.attributes || {};
              return {song: {title: t.title, artists: t.artists.map(function (x) { return x.name; }),
                album: s(now.albumName || attrs.albumName || '', 200),
                durationMs: +attrs.durationInMillis || t.durationMs}};
            },
            lyrics: async function (a) {
              function empty(reason, status) {
                return { lines: [], synced: false, reason: reason, httpStatus: status || 0 };
              }
              var p = parse(a.uri);
              if (!p || (p.type !== 'songs' && p.type !== 'library-songs')) return empty('unsupported');
              if (!signedIn()) return empty('sign-in');
              var id;
              try { id = await lyricSongId(p); }
              catch (e) { return empty('lookup', apiStatus(e)); }
              if (!id) return empty('no-catalog');
              var path = '/v1/catalog/' + storefront + '/songs/' + encodeURIComponent(id);
              async function read(suffix) {
                try {
                  var reply = await api(path + suffix);
                  var attrs = reply.item && reply.item.attributes;
                  if (!attrs || !attrs.ttml) return empty('empty', reply.status);
                  var result = ttmlLines(attrs.ttml);
                  if (!result.lines.length) return empty('parse', reply.status);
                  result.httpStatus = reply.status;
                  return result;
                } catch (e) { return Object.assign(empty('request', apiStatus(e)), {catalogId: id}); }
              }
              var syllables = await read('/syllable-lyrics');
              if (syllables.synced) return syllables;
              var lines = await read('/lyrics');
              if (lines.synced || (!syllables.lines.length && lines.lines.length)) return lines;
              if (syllables.lines.length) return syllables;
              return lines.reason === 'request' && !lines.httpStatus && syllables.httpStatus >= 400 ? syllables : lines;
            },
            audio: function () {
              return { qualities: [{ id: '256', name: 'High', detail: 'AAC, 256 kbps' }, { id: '64', name: 'Standard', detail: 'AAC, 64 kbps, for slow connections' }],
                quality: +mk().bitrate === 64 ? '64' : '256' };
            }
          };
          var queueKeys = { albums: 'album', 'library-albums': 'album', playlists: 'playlist', 'library-playlists': 'playlist', stations: 'station' };
          function one(p) {
            if (p.type === 'music-videos') return { musicVideo: p.id, startPlaying: true };
            if (/songs$/.test(p.type)) return { song: p.id, startPlaying: true };
            if (queueKeys[p.type]) { var q = { startPlaying: true }; q[queueKeys[p.type]] = p.id; return q; }
            return null;
          }
          function isLibraryId(id) { return typeof id === 'string' && /^(?:i|l|p)\./.test(id); }
          function isLibraryQueue(q) {
            if (!q) return false;
            if (isLibraryId(q.song) || isLibraryId(q.album) || isLibraryId(q.playlist)) return true;
            if (Array.isArray(q.songs)) {
              for (var i = 0; i < q.songs.length; i++) if (isLibraryId(q.songs[i])) return true;
            }
            if (Array.isArray(q.items)) {
              for (var j = 0; j < q.items.length; j++) {
                var it = q.items[j];
                if (it && (isLibraryId(it.id) || (typeof it.type === 'string' && it.type.indexOf('library-') === 0))) return true;
              }
            }
            return false;
          }
          function isFetchError(msg, diag) {
            var low = String(msg || '').toLowerCase();
            if (low.indexOf('/v1/me/library/') >= 0) return true;
            if (diag && String(diag.url || '').toLowerCase().indexOf('/v1/me/library/') >= 0) return true;
            return low.indexOf('request_error') >= 0 || low.indexOf('network_error') >= 0 || low.indexOf('not_found') >= 0
              || low.indexOf('unable to read body as json') >= 0;
          }
          function isWebPlaybackFailure(msg, diag) {
            var low = String(msg || '').toLowerCase();
            if (low.indexOf('unsupported_error') >= 0) return true;
            return !!(diag && diag.status >= 400 && /\/webplayback/i.test(String(diag.url || '')));
          }
          function describeErr(e) {
            if (!e) return '';
            var parts = [];
            var name = e.name && e.name !== 'Error' ? String(e.name) : '';
            var code = e.errorCode ? String(e.errorCode) : '';
            if (name) parts.push(name);
            if (code && code !== name) parts.push(code);
            if (e.message) parts.push(String(e.message));
            return (parts.length ? parts.join(': ') : String(e)).slice(0, 220);
          }
          function classifyErr(msg, diag, libraryFailed) {
            var low = String(msg || '').toLowerCase();
            var diagUrl = diag && diag.url ? String(diag.url).toLowerCase() : '';
            if (low.indexOf('media_license') >= 0 || low.indexOf('license') >= 0 || low.indexOf('drm') >= 0 || low.indexOf('eme') >= 0
                || (diag && diag.status >= 400 && diagUrl.indexOf('license') >= 0)) return 'license';
            if (low.indexOf('notallowederror') >= 0 || low.indexOf('autoplay') >= 0 || low.indexOf('user didn\'t interact') >= 0) return 'autoplay';
            if (low.indexOf('unauthorized') >= 0 || low.indexOf('not authorized') >= 0 || low.indexOf('authorization_error') >= 0) return 'auth';
            if (diag && diag.status === 403 && (String(diag.body || '').indexOf('40300') >= 0 || diagUrl.indexOf('play.itunes.apple.com') >= 0)) return 'auth';
            if (diag && diag.status === 401) return 'token';
            if (low.indexOf('network_error') >= 0 || (diag && diag.status === 0)) return 'network';
            if (libraryFailed) return 'library';
            if (low.indexOf('request_error') >= 0 || low.indexOf('unable to read body as json') >= 0) return 'request';
            return 'error';
          }
          // Match the entire order: otherwise a jump could preserve stale Next/Previous tracks.
          function jumpTarget(m, q) {
            var requested = q.items || q.songs;
            if (!requested || requested.length < 2 || m.shuffleMode !== 0 ||
                typeof m.changeToMediaAtIndex !== 'function' || !m.nowPlayingItem) return null;
            var loaded = m.queue && m.queue.items, at = q.startWith;
            if (!loaded || loaded.length !== requested.length || nowIndex(m) === at) return null;
            for (var i = 0; i < requested.length; i++) {
              var item = loaded[i], id = q.items ? requested[i].id : requested[i];
              if (!item || item.isAutoplay || item.isPlayable === false || !id || String(item.id) !== id) return null;
              if (q.items && !/^(library-)?songs$/.test(requested[i].type)) return null;
              if (item.type && !/^(song|songs|librarySong|library-song|library-songs)$/.test(item.type)) return null;
            }
            var selectedId = String(loaded[at].id);
            return String(m.nowPlayingItem.id) === selectedId ? null : selectedId;
          }
          var queueRequest = 0;
          function startQueue(m, q, station) {
            var request = ++queueRequest, target = null;
            function onTarget() {
              return !target || (nowIndex(m) === q.startWith && m.nowPlayingItem && String(m.nowPlayingItem.id) === target);
            }
            var loadOnly = Object.assign({}, q);
            delete loadOnly.startPlaying;
            var libraryQ = !station && isLibraryQueue(q);
            fetchDiag.clear();
            var playErr = null, states = [];
            function onErr(e) { var msg = describeErr(e); if (msg) playErr = msg; }
            function onState(e) { var st = e && typeof e.state === 'number' ? e.state : m.playbackState; if (states.length < 12) states.push(st); }
            try { m.addEventListener('mediaPlaybackError', onErr); } catch (_) {}
            try { m.addEventListener('playbackStateDidChange', onState); } catch (_) {}
            function cleanup() {
              try { m.removeEventListener('mediaPlaybackError', onErr); } catch (_) {}
              try { m.removeEventListener('playbackStateDidChange', onState); } catch (_) {}
            }
            function fail(msg, reason) {
              cleanup();
              return fetchDiag.settle().then(function () {
                if (request !== queueRequest) return { ok: false, error: 'playback replaced', reason: 'replaced' };
                var diag = fetchDiag.last();
                var baseReason = classifyErr(msg, diag, false);
                var nonLib = baseReason === 'license' || baseReason === 'auth' || baseReason === 'token' || baseReason === 'autoplay';
                var libFailed = libraryQ && !nonLib && (isFetchError(msg, diag) || isWebPlaybackFailure(msg, diag));
                var httpPart = diag ? (' http=' + diag.status + (diag.body ? ' body=' + diag.body : ' body=<empty>')) : '';
                var detail = (msg || 'playback did not start') + ' [state=' + m.playbackState + ' states=[' + states.join(',') + '] playing=' + !!m.isPlaying + ' auth=' + !!m.isAuthorized + httpPart + ']';
                var out = { ok: false, error: detail.slice(0, 420), reason: reason || classifyErr(msg, diag, libFailed), libraryFetchFailed: libFailed };
                if (diag) {
                  out.httpStatus = diag.status;
                  out.httpBody = diag.body || '';
                  out.httpUrl = diag.url || '';
                }
                return out;
              });
            }
            function waitPlaying() {
              return new Promise(function (resolve) {
                var settled = false, playingSince = 0, startAt = Date.now(), seenLoading = false;
                function finish(res) {
                  if (settled) return;
                  settled = true;
                  clearInterval(iv);
                  try { m.removeEventListener('playbackTimeDidChange', check); } catch (_) {}
                  try { m.removeEventListener('playbackStateDidChange', check); } catch (_) {}
                  if (res === true) {
                    cleanup();
                    res = { ok: true, kitQueueMs: startAt - queuedAt, kitConfirmMs: Date.now() - startAt, kitReused: !!target };
                  }
                  resolve(res);
                }
                function check() {
                  if (settled) return;
                  if (request !== queueRequest) { finish(fail('playback replaced')); return; }
                  if (playErr) { finish(fail(playErr)); return; }
                  if (!onTarget()) {
                    if (Date.now() - startAt >= 5000) finish(fail('timed out switching songs', 'timeout'));
                    return;
                  }
                  var st = m.playbackState;
                  if (st === 1 || st === 8) seenLoading = true;
                  if (m.isPlaying && (+m.currentPlaybackTime || 0) > 0.05) { finish(true); return; }
                  if (m.isPlaying && st === 2) {
                    if (!playingSince) playingSince = Date.now();
                    if (Date.now() - playingSince >= 650) { finish(true); return; }
                  } else {
                    playingSince = 0;
                    if (seenLoading && (st === 3 || st === 4 || st === 6)) { finish(fail('playback ended at state ' + st)); return; }
                  }
                  if (Date.now() - startAt >= 5000) finish(fail('timed out waiting for playback', 'timeout'));
                }
                // Hidden WebView timers can be batched. Confirm actual playback on the first
                // moving clock event; keep the fallback for players missing those events.
                var iv = setInterval(check, 80);
                try { m.addEventListener('playbackTimeDidChange', check); } catch (_) {}
                try { m.addEventListener('playbackStateDidChange', check); } catch (_) {}
                check();
              });
            }
            var firstErr = null, queuedAt = Date.now();
            function load(options) { return station ? m.setStationQueue(options) : m.setQueue(options); }
            async function loadQueue() {
              if (request !== queueRequest) return;
              target = !station && jumpTarget(m, q);
              if (target) {
                try {
                  if (await m.changeToMediaAtIndex(q.startWith) !== false) return;
                } catch (e) {
                  if (playErr || request !== queueRequest) throw e;
                }
                if (request !== queueRequest || playErr) return;
                target = null;
                fetchDiag.clear();
              }
              try { return await load(q); }
              catch (e) {
                firstErr = describeErr(e);
                var lastDiag = fetchDiag.last();
                if (request !== queueRequest || isFetchError(firstErr, lastDiag) || (!station && isWebPlaybackFailure(firstErr, lastDiag))) throw e;
                return load(loadOnly);
              }
            }
            return loadQueue().then(function () {
              if (request !== queueRequest) return fail('playback replaced');
              if (playErr) return fail(playErr);
              if (m.isPlaying || m.playbackState === 2 || m.playbackState === 1 || m.playbackState === 8) return waitPlaying();
              return Promise.resolve().then(function () { return m.play(); }).then(function () {
                if (playErr) return fail(playErr);
                return waitPlaying();
              }, function (e) { return fail(playErr || describeErr(e) || firstErr || 'play rejected'); });
            }, function (e) { return fail(playErr || describeErr(e) || firstErr || (station ? 'setStationQueue failed' : 'setQueue failed')); });
          }
          function startStationQueue(m, q, fallbackId) {
            if (typeof m.setStationQueue === 'function') return startQueue(m, q, true);
            if (q && q.song) return startQueue(m, { song: q.song, startPlaying: true });
            if (q && q.artist) return startQueue(m, { station: 'ra.' + q.artist, startPlaying: true });
            return startQueue(m, { station: 'ra.' + fallbackId, startPlaying: true });
          }
          var acts = {
            play: function (a) {
              var song = parse(a.uri), ctx = parse(a.text), m = mk(), index = a.number | 0;
              if (ctx && ctx.type === 'song-station') return startStationQueue(m, { song: ctx.id, startPlaying: true }, ctx.id);
              if (song && song.type === 'song-station') return startStationQueue(m, { song: song.id, startPlaying: true }, song.id);
              if (ctx && queueKeys[ctx.type]) {
                var q = {}; q[queueKeys[ctx.type]] = ctx.id; q.startPlaying = true;
                if (song && index >= 0) q.startWith = index;
                return startQueue(m, q);
              }
              var q1 = song ? one(song) : ctx ? one(ctx) : null;
              return q1 ? startQueue(m, q1) : false;
            },
            enqueue: function (a) {
              var p = parse(a.uri), q = p && one(p);
              if (!q) return false;
              var m = mk();
              if (!m.nowPlayingItem) return startQueue(m, q);
              delete q.startPlaying;
              return Promise.resolve(m.playLater(q)).then(function () { return true; });
            },
            playNext: function (a) {
              var p = parse(a.uri), q = p && one(p);
              if (!q) return false;
              var m = mk();
              if (!m.nowPlayingItem) return startQueue(m, q);
              delete q.startPlaying;
              return Promise.resolve(m.playNext(q)).then(function () { return true; });
            },
            skipTo: function (a) {
              var m = mk(), items = queueItems(), at = parseInt(a.uid, 10);
              function jump(i) {
                queueRequest++;
                return Promise.resolve(m.changeToMediaAtIndex(i)).then(function () { return true; });
              }
              if (at >= 0 && items[at] && queueTrack(items[at]).uri === a.uri) return jump(at);
              for (var i = 0; i < items.length; i++) {
                var t = queueTrack(items[i]);
                if (t && t.uri === a.uri) return jump(i);
              }
              return false;
            },
            dequeue: function (a) {
              var m = mk(), at = parseInt(a.uid, 10), item = queueItems()[at];
              if (!(at > nowIndex(m)) || !item || queueTrack(item).uri !== a.uri) return false;
              m.queue.remove(at);
              return true;
            },
            clearQueue: function () {
              var m = mk(), i = nowIndex(m), items = queueItems();
              for (var k = items.length - 1; k > i; k--) if (!items[k].isAutoplay) m.queue.remove(k);
              return true;
            },
            autoplay: function (a) { mk().autoplayEnabled = !!a.on; return true; },
            station: function (a) {
              var p = parse(a.uri);
              if (!p) return false;
              if (p.type === 'stations') return startQueue(mk(), { station: p.id, startPlaying: true });
              if (p.type === 'song-station' || /songs$/.test(p.type)) return startStationQueue(mk(), { song: p.id, startPlaying: true }, p.id);
              if (/artists$/.test(p.type)) return startStationQueue(mk(), { artist: p.id, startPlaying: true }, p.id);
              return startQueue(mk(), { station: 'ra.' + p.id, startPlaying: true });
            },
            shuffle: function (a) { mk().shuffleMode = a.on ? 1 : 0; return true; },
            repeat: function (a) { mk().repeatMode = toKit[Math.max(0, Math.min(2, a.number | 0))]; return true; },
            audio: function (a) {
              if ([64, 256].indexOf(a.number) < 0) return false;
              mk().bitrate = a.number;
              try { localStorage.setItem('exo.bitrate', String(a.number)); } catch (_) {}
              return true;
            }
          };
          return {
            status: function () { return { ready: !!instance, signedIn: signedIn(), playing: !!instance && !!instance.isPlaying, hasItem: !!instance && !!instance.nowPlayingItem }; },
            userToken: function () { try { var t = instance && instance.musicUserToken; return typeof t === 'string' ? t : ''; } catch (_) { return ''; } },
            parseLyrics: ttmlLines,
            lastFetchDiag: function () { return fetchDiag.last(); },
            setStorefront: function (sf) { if (sf) storefront = String(sf); return true; },
            configure: configure,
            authorize: authorize,
            cancelAuthorize: cancelAuthorize,
            view: function (name, a) {
              if (!views[name]) return Promise.resolve({ error: 'unknown view' });
              try {
                return Promise.resolve(views[name](a || {})).catch(function (e) { return { error: String(e && e.message || e).slice(0, 200) }; });
              } catch (e) { return Promise.resolve({ error: String(e && e.message || e).slice(0, 200) }); }
            },
            act: function (name, a) {
              if (!acts[name]) return Promise.resolve({ ok: false, error: 'unknown action' });
              try {
                return Promise.resolve(acts[name](a || {})).then(function (v) {
                  if (v && typeof v === 'object' && typeof v.ok === 'boolean') return v;
                  return v === false ? { ok: false, error: name + ' refused' } : { ok: true };
                }, function (e) { return { ok: false, error: String(e && e.message || e).slice(0, 200) }; });
              } catch (e) { return Promise.resolve({ ok: false, error: String(e && e.message || e).slice(0, 200) }); }
            },
            playSongs: function (ids, startWith) {
              if (!ids || !ids.length) return Promise.resolve({ ok: false, error: 'nothing to play' });
              try {
                return Promise.resolve(startQueue(mk(), { songs: ids, startWith: Math.max(0, Math.min(startWith | 0, ids.length - 1)), startPlaying: true })).then(function (v) {
                  if (v && typeof v === 'object' && typeof v.ok === 'boolean') return v;
                  return v === false ? { ok: false, error: 'play refused' } : { ok: true };
                }, function (e) { return { ok: false, error: String(e && e.message || e).slice(0, 200) }; });
              } catch (e) { return Promise.resolve({ ok: false, error: String(e && e.message || e).slice(0, 200) }); }
            },
            playItems: function (items, startWith) {
              if (!items || !items.length) return Promise.resolve({ ok: false, error: 'nothing to play' });
              try {
                return Promise.resolve(startQueue(mk(), { items: items, startWith: Math.max(0, Math.min(startWith | 0, items.length - 1)), startPlaying: true })).then(function (v) {
                  if (v && typeof v === 'object' && typeof v.ok === 'boolean') return v;
                  return v === false ? { ok: false, error: 'play refused' } : { ok: true };
                }, function (e) { return { ok: false, error: String(e && e.message || e).slice(0, 200) }; });
              } catch (e) { return Promise.resolve({ ok: false, error: String(e && e.message || e).slice(0, 200) }); }
            }
          };
        })();
        </script>
        </body>
        </html>
        """;
}